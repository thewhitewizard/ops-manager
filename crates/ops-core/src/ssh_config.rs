//! Reader for OpenSSH client configuration files.
//!
//! Follows `ssh_config(5)`: blocks apply in file order and, for each option,
//! the first value obtained wins. The file is only ever read, never written.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Serialize;

use crate::{Error, Result};

const MAX_INCLUDE_DEPTH: usize = 16;
const DEFAULT_IDENTITIES: [&str; 3] = ["id_ed25519", "id_ecdsa", "id_rsa"];

/// Facts about the local machine needed to expand `~`, `%d` and defaults.
#[derive(Debug, Clone)]
pub struct LocalUser {
    pub name: String,
    pub home: PathBuf,
}

impl LocalUser {
    pub fn current() -> Self {
        let name = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_default();
        Self {
            name,
            home: std::env::home_dir().unwrap_or_default(),
        }
    }
}

/// What to do with a server whose key has never been seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownHostKey {
    Ask,
    Accept,
    Reject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMethod {
    PublicKey,
    KeyboardInteractive,
    Password,
}

/// Fully resolved settings for one host.
#[derive(Debug, Clone)]
pub struct HostSettings {
    pub alias: String,
    pub hostname: String,
    pub port: u16,
    pub user: String,
    pub identity_files: Vec<PathBuf>,
    /// True when the identities come from the file rather than from defaults.
    pub explicit_identities: bool,
    pub identities_only: bool,
    pub proxy_jump: Vec<String>,
    pub unknown_host_key: UnknownHostKey,
    pub auth_methods: Vec<AuthMethod>,
    pub keepalive: Duration,
}

/// What the sidebar needs to know about a host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSummary {
    pub alias: String,
    pub hostname: String,
    pub port: u16,
    pub user: String,
}

#[derive(Debug, Default)]
pub struct SshConfig {
    blocks: Vec<Block>,
    warnings: Vec<String>,
    user: Option<LocalUser>,
}

#[derive(Debug)]
struct Block {
    patterns: Vec<Pattern>,
    options: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
struct Pattern {
    glob: String,
    negated: bool,
}

impl SshConfig {
    /// Loads a configuration. A missing file is an empty configuration.
    pub fn load(path: &Path, user: LocalUser) -> Result<Self> {
        let mut parser = Parser::new(&user, path.parent().unwrap_or(Path::new(".")));
        match fs::read_to_string(path) {
            Ok(text) => parser.parse(&text, 0),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        Ok(Self {
            blocks: parser.blocks,
            warnings: parser.warnings,
            user: Some(user),
        })
    }

    /// Parts of the file that were understood but could not be honoured.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Hosts that can be connected to by name, in file order.
    pub fn hosts(&self) -> Vec<HostSummary> {
        let mut aliases: Vec<&str> = Vec::new();
        for pattern in self.blocks.iter().flat_map(|block| &block.patterns) {
            if pattern.is_concrete() && !aliases.contains(&pattern.glob.as_str()) {
                aliases.push(&pattern.glob);
            }
        }
        aliases
            .into_iter()
            .map(|alias| {
                let settings = self.settings(alias);
                HostSummary {
                    alias: settings.alias,
                    hostname: settings.hostname,
                    port: settings.port,
                    user: settings.user,
                }
            })
            .collect()
    }

    /// Settings for a host listed in the file.
    pub fn resolve(&self, alias: &str) -> Result<HostSettings> {
        if !self.hosts().iter().any(|host| host.alias == alias) {
            return Err(Error::UnknownHost(alias.to_owned()));
        }
        self.resolve_any(alias)
    }

    /// Settings for a `ProxyJump` hop: an alias or a literal `user@host:port`.
    pub fn resolve_jump(&self, hop: &str) -> Result<HostSettings> {
        let hop = hop.strip_prefix("ssh://").unwrap_or(hop);
        let (user, address) = match hop.rsplit_once('@') {
            Some((user, address)) => (Some(user), address),
            None => (None, hop),
        };
        let (host, port) = split_port(address);
        let mut settings = self.resolve_any(host)?;
        if let Some(user) = user {
            settings.user = user.to_owned();
        }
        if let Some(port) = port {
            settings.port = port;
        }
        Ok(settings)
    }

    fn resolve_any(&self, alias: &str) -> Result<HostSettings> {
        let command = self.first(alias, "proxycommand");
        if command.is_some_and(|value| !value.eq_ignore_ascii_case("none")) {
            return Err(Error::UnsupportedOption {
                host: alias.to_owned(),
                option: "ProxyCommand",
            });
        }
        Ok(self.settings(alias))
    }

    fn settings(&self, alias: &str) -> HostSettings {
        let local = self.user.clone().unwrap_or_else(LocalUser::current);
        let hostname = self
            .first(alias, "hostname")
            .map_or_else(|| alias.to_owned(), |name| name.replace("%h", alias));
        let user = self.first(alias, "user").unwrap_or(&local.name).to_owned();

        let configured: Vec<&str> = self
            .all(alias, "identityfile")
            .filter(|value| !value.eq_ignore_ascii_case("none"))
            .collect();
        let explicit_identities = !configured.is_empty();
        let identity_files = if explicit_identities {
            configured
                .into_iter()
                .map(|path| expand(path, &local, &hostname, &user))
                .collect()
        } else {
            let directory = local.home.join(".ssh");
            DEFAULT_IDENTITIES.map(|name| directory.join(name)).into()
        };

        HostSettings {
            alias: alias.to_owned(),
            port: self
                .first(alias, "port")
                .and_then(|port| port.parse().ok())
                .unwrap_or(22),
            identity_files,
            explicit_identities,
            identities_only: self.flag(alias, "identitiesonly").unwrap_or(false),
            proxy_jump: self
                .first(alias, "proxyjump")
                .filter(|value| !value.eq_ignore_ascii_case("none"))
                .map(|value| value.split(',').map(|hop| hop.trim().to_owned()).collect())
                .unwrap_or_default(),
            unknown_host_key: self.unknown_host_key(alias),
            auth_methods: self.auth_methods(alias),
            keepalive: self
                .first(alias, "serveraliveinterval")
                .and_then(|seconds| seconds.parse().ok())
                .filter(|seconds| *seconds > 0)
                .map_or(Duration::from_secs(20), Duration::from_secs),
            hostname,
            user,
        }
    }

    fn unknown_host_key(&self, alias: &str) -> UnknownHostKey {
        let value = self.first(alias, "stricthostkeychecking");
        match value.map(str::to_ascii_lowercase).as_deref() {
            Some("no" | "off" | "accept-new") => UnknownHostKey::Accept,
            Some("yes") => UnknownHostKey::Reject,
            _ => UnknownHostKey::Ask,
        }
    }

    fn auth_methods(&self, alias: &str) -> Vec<AuthMethod> {
        let allowed = |method: &AuthMethod| {
            let option = match method {
                AuthMethod::PublicKey => "pubkeyauthentication",
                AuthMethod::KeyboardInteractive => "kbdinteractiveauthentication",
                AuthMethod::Password => "passwordauthentication",
            };
            self.flag(alias, option).unwrap_or(true)
        };
        self.first(alias, "preferredauthentications")
            .unwrap_or("publickey,keyboard-interactive,password")
            .split(',')
            .filter_map(|name| match name.trim() {
                "publickey" => Some(AuthMethod::PublicKey),
                "keyboard-interactive" => Some(AuthMethod::KeyboardInteractive),
                "password" => Some(AuthMethod::Password),
                _ => None,
            })
            .filter(allowed)
            .collect()
    }

    fn all<'a>(&'a self, alias: &'a str, option: &'a str) -> impl Iterator<Item = &'a str> {
        self.blocks
            .iter()
            .filter(move |block| block.applies_to(alias))
            .flat_map(|block| &block.options)
            .filter(move |(name, _)| name == option)
            .map(|(_, value)| value.as_str())
    }

    fn first(&self, alias: &str, option: &str) -> Option<&str> {
        self.blocks
            .iter()
            .filter(|block| block.applies_to(alias))
            .flat_map(|block| &block.options)
            .find(|(name, _)| name == option)
            .map(|(_, value)| value.as_str())
    }

    fn flag(&self, alias: &str, option: &str) -> Option<bool> {
        self.first(alias, option)
            .map(|value| value.eq_ignore_ascii_case("yes") || value.eq_ignore_ascii_case("true"))
    }
}

impl Block {
    fn applies_to(&self, alias: &str) -> bool {
        let mut matched = false;
        for pattern in &self.patterns {
            if wildcard_match(pattern.glob.as_bytes(), alias.as_bytes()) {
                if pattern.negated {
                    return false;
                }
                matched = true;
            }
        }
        matched
    }
}

impl Pattern {
    fn parse(text: &str) -> Self {
        let (glob, negated) = match text.strip_prefix('!') {
            Some(rest) => (rest, true),
            None => (text, false),
        };
        Self {
            glob: glob.to_owned(),
            negated,
        }
    }

    fn is_concrete(&self) -> bool {
        !self.negated && !self.glob.contains(['*', '?'])
    }
}

struct Parser<'a> {
    user: &'a LocalUser,
    base: &'a Path,
    blocks: Vec<Block>,
    warnings: Vec<String>,
}

impl<'a> Parser<'a> {
    fn new(user: &'a LocalUser, base: &'a Path) -> Self {
        let mut parser = Self {
            user,
            base,
            blocks: Vec::new(),
            warnings: Vec::new(),
        };
        parser.open_block(vec![Pattern::parse("*")]);
        parser
    }

    fn open_block(&mut self, patterns: Vec<Pattern>) {
        self.blocks.push(Block {
            patterns,
            options: Vec::new(),
        });
    }

    fn parse(&mut self, text: &str, depth: usize) {
        for line in text.lines() {
            let Some((keyword, value)) = split_line(line) else {
                continue;
            };
            match keyword.as_str() {
                "host" => self.open_block(words(value).iter().map(|w| Pattern::parse(w)).collect()),
                "match" => self.parse_match(value),
                "include" => self.include(value, depth),
                _ => {
                    let value = match words(value).as_slice() {
                        [single] => single.clone(),
                        _ => value.to_owned(),
                    };
                    if let Some(block) = self.blocks.last_mut() {
                        block.options.push((keyword, value));
                    }
                }
            }
        }
    }

    fn parse_match(&mut self, criteria: &str) {
        if criteria.trim().eq_ignore_ascii_case("all") {
            self.open_block(vec![Pattern::parse("*")]);
        } else {
            self.warnings.push(format!(
                "Ignored “Match {criteria}”: conditions are not supported"
            ));
            self.open_block(Vec::new());
        }
    }

    fn include(&mut self, value: &str, depth: usize) {
        if depth >= MAX_INCLUDE_DEPTH {
            self.warnings
                .push("Ignored Include: too many levels".into());
            return;
        }
        let enclosing = self
            .blocks
            .last()
            .map(|block| block.patterns.clone())
            .unwrap_or_default();
        for word in words(value) {
            let path = self.base.join(expand(&word, self.user, "", ""));
            let Ok(matches) = glob::glob(&path.to_string_lossy()) else {
                self.warnings.push(format!("Ignored Include {word}"));
                continue;
            };
            for file in matches.flatten() {
                match fs::read_to_string(&file) {
                    Ok(text) => self.parse(&text, depth + 1),
                    Err(error) => self
                        .warnings
                        .push(format!("Cannot read {}: {error}", file.display())),
                }
                // Hosts declared by the included file end with it.
                self.open_block(enclosing.clone());
            }
        }
    }
}

/// Splits `Keyword value` or `Keyword=value`, lowercasing the keyword.
fn split_line(line: &str) -> Option<(String, &str)> {
    let line = line.trim_start_matches('\u{feff}').trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let (keyword, rest) = line.split_at(end);
    let rest = rest.trim_start();
    let value = rest.strip_prefix('=').unwrap_or(rest).trim();
    Some((keyword.to_ascii_lowercase(), value))
}

/// Splits on whitespace, honouring double quotes and trailing comments.
fn words(value: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for character in value.chars() {
        match character {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '#' if !quoted && !started => break,
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(current);
    }
    words
}

fn expand(path: &str, local: &LocalUser, hostname: &str, user: &str) -> PathBuf {
    let home = local.home.to_string_lossy();
    let mut expanded = String::with_capacity(path.len());
    let mut characters = path.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            expanded.push(character);
            continue;
        }
        match characters.next() {
            Some('%') => expanded.push('%'),
            Some('d') => expanded.push_str(&home),
            Some('h') => expanded.push_str(hostname),
            Some('r') => expanded.push_str(user),
            Some('u') => expanded.push_str(&local.name),
            Some(other) => expanded.extend(['%', other]),
            None => expanded.push('%'),
        }
    }
    match expanded.strip_prefix('~') {
        Some("") => local.home.clone(),
        Some(rest) if rest.starts_with(['/', '\\']) => local.home.join(&rest[1..]),
        _ => PathBuf::from(expanded),
    }
}

fn split_port(address: &str) -> (&str, Option<u16>) {
    if let Some(bracketed) = address.strip_prefix('[')
        && let Some((host, rest)) = bracketed.split_once(']')
    {
        return (host, rest.strip_prefix(':').and_then(|p| p.parse().ok()));
    }
    match address.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => (host, port.parse().ok()),
        _ => (address, None),
    }
}

/// Matches `*` and `?` without backtracking blow-up.
fn wildcard_match(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(b'*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(&c) if c == b'?' || c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((star_p, star_t)) => {
                    star = Some((star_p, star_t + 1));
                    p = star_p + 1;
                    t = star_t + 1;
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user() -> LocalUser {
        LocalUser {
            name: "alice".into(),
            home: PathBuf::from("/home/alice"),
        }
    }

    fn parse(text: &str) -> SshConfig {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config");
        fs::write(&path, text).unwrap();
        SshConfig::load(&path, user()).unwrap()
    }

    #[test]
    fn lists_concrete_hosts_in_file_order() {
        let config = parse(
            "Host *\n  User ops\nHost web db\n  HostName %h.example.com\nHost *.lan !nas.lan\nHost pi\n  Port 2222\n  User pi\n",
        );
        let hosts: Vec<_> = config
            .hosts()
            .into_iter()
            .map(|h| format!("{} {}@{}:{}", h.alias, h.user, h.hostname, h.port))
            .collect();
        assert_eq!(
            hosts,
            [
                "web ops@web.example.com:22",
                "db ops@db.example.com:22",
                "pi ops@pi:2222"
            ]
        );
    }

    #[test]
    fn first_value_wins_but_identities_accumulate() {
        let config = parse(
            "Host web\n  Port 2200\n  IdentityFile ~/.ssh/web\nHost *\n  Port 22\n  IdentityFile %d/.ssh/%r\n",
        );
        let web = config.resolve("web").unwrap();
        assert_eq!(web.port, 2200);
        assert_eq!(
            web.identity_files,
            [
                PathBuf::from("/home/alice/.ssh/web"),
                PathBuf::from("/home/alice/.ssh/alice")
            ]
        );
        assert!(web.explicit_identities);
    }

    #[test]
    fn falls_back_to_default_identities() {
        let config = parse("Host web\n");
        let web = config.resolve("web").unwrap();
        assert!(!web.explicit_identities);
        assert_eq!(web.identity_files.len(), DEFAULT_IDENTITIES.len());
    }

    #[test]
    fn accepts_equals_quotes_comments_and_mixed_case() {
        let config =
            parse("HOST=web # main\n\tidentityfile = \"~/my keys/web\"\n\tPORT=2022\n# done\n");
        let web = config.resolve("web").unwrap();
        assert_eq!(web.port, 2022);
        assert_eq!(
            web.identity_files,
            [PathBuf::from("/home/alice/my keys/web")]
        );
        assert_eq!(config.hosts().len(), 1);
    }

    #[test]
    fn includes_do_not_leak_their_host_scope() {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir(directory.path().join("conf.d")).unwrap();
        fs::write(directory.path().join("conf.d/pi"), "Host pi\n  User pi\n").unwrap();
        let path = directory.path().join("config");
        fs::write(&path, "Include conf.d/*\nPort 2222\nHost web\n").unwrap();
        let config = SshConfig::load(&path, user()).unwrap();
        assert_eq!(config.resolve("pi").unwrap().user, "pi");
        assert_eq!(config.resolve("web").unwrap().port, 2222);
        assert_eq!(config.resolve("web").unwrap().user, "alice");
    }

    #[test]
    fn unsupported_parts_are_reported_not_guessed() {
        let config = parse(
            "Host web\nMatch host web exec true\n  User root\nMatch all\n  Port 23\nHost old\n  ProxyCommand nc %h %p\n",
        );
        assert_eq!(config.resolve("web").unwrap().user, "alice");
        assert_eq!(config.resolve("web").unwrap().port, 23);
        assert_eq!(config.warnings().len(), 1);
        assert!(matches!(
            config.resolve("old"),
            Err(Error::UnsupportedOption { .. })
        ));
    }

    #[test]
    fn resolves_jump_hosts() {
        let config = parse(
            "Host bastion\n  HostName 10.0.0.1\n  User jump\nHost web\n  ProxyJump bastion,root@[fe80::1]:2200\n",
        );
        let web = config.resolve("web").unwrap();
        let hops: Vec<_> = web
            .proxy_jump
            .iter()
            .map(|hop| config.resolve_jump(hop).unwrap())
            .collect();
        assert_eq!(
            (hops[0].hostname.as_str(), hops[0].user.as_str()),
            ("10.0.0.1", "jump")
        );
        assert_eq!(
            (
                hops[1].hostname.as_str(),
                hops[1].user.as_str(),
                hops[1].port
            ),
            ("fe80::1", "root", 2200)
        );
    }

    #[test]
    fn honours_authentication_preferences() {
        let config = parse(
            "Host web\n  PreferredAuthentications publickey\nHost db\n  PasswordAuthentication no\nHost *\n  StrictHostKeyChecking no\n",
        );
        let web = config.resolve("web").unwrap();
        assert_eq!(web.auth_methods, [AuthMethod::PublicKey]);
        assert_eq!(web.unknown_host_key, UnknownHostKey::Accept);
        assert_eq!(
            config.resolve("db").unwrap().auth_methods,
            [AuthMethod::PublicKey, AuthMethod::KeyboardInteractive]
        );
    }

    #[test]
    fn missing_file_is_empty() {
        let config = SshConfig::load(Path::new("/nowhere/config"), user()).unwrap();
        assert!(config.hosts().is_empty());
        assert!(matches!(config.resolve("x"), Err(Error::UnknownHost(_))));
    }

    #[test]
    fn wildcards() {
        assert!(wildcard_match(b"*.lan", b"nas.lan"));
        assert!(wildcard_match(b"web-?", b"web-1"));
        assert!(wildcard_match(b"a*b*c", b"axxbxbxc"));
        assert!(!wildcard_match(b"web-?", b"web-10"));
        assert!(!wildcard_match(b"", b"a"));
    }
}
