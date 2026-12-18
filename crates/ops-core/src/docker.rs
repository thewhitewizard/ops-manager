//! Containers of a remote Docker engine, read through its command line.

mod cleanup;

use std::{collections::HashMap, fmt, net::IpAddr, time::Duration};

use serde::{Deserialize, Serialize};
use tokio::sync::OnceCell;

use crate::{
    Error, Result,
    connection::{Connection, Output},
};

pub use cleanup::{Choice, Cleaned, Fate, ImageReference, Item, Leftovers, Unnamed, UnusedImage};

const PROBE: &str = "version --format '{{.Server.Version}}'";
const LIST: &str = concat!(
    r#"ps --all --no-trunc --format '{"id":{{json .ID}},"name":{{json .Names}},"#,
    r#""image":{{json .Image}},"state":{{json .State}},"status":{{json .Status}},"#,
    r#""ports":{{json .Ports}},"#,
    r#""project":{{json (.Label "com.docker.compose.project")}},"#,
    r#""service":{{json (.Label "com.docker.compose.service")}}}'"#
);
const ROOT: &str = "info --format '{{.DockerRootDir}}'";
const USAGE: &str = "system df --format '{{json .}}'";
/// Docker walks through its volumes to measure them.
const USAGE_TIMEOUT: Duration = Duration::from_secs(120);
const LOG_LINES: u32 = 500;
/// Docker gives each container 10 seconds to stop, sometimes one after another.
const ACTION_TIMEOUT: Duration = Duration::from_secs(180);
/// Only the settings named here leave the host: never a password.
const SETTINGS: &str = concat!(
    "container inspect --format ",
    r#"'{{.Name}}{{range .Config.Env}}{{$pair := split . "="}}"#,
    r#"{{if or (eq (index $pair 0) "POSTGRES_USER") (eq (index $pair 0) "POSTGRES_DB")"#,
    r#" (eq (index $pair 0) "MONGO_INITDB_ROOT_USERNAME") (eq (index $pair 0) "MONGO_INITDB_DATABASE")"#,
    r#" (eq (index $pair 0) "MONGODB_USERNAME") (eq (index $pair 0) "MONGODB_DATABASE")"#,
    r#" (eq (index $pair 0) "MONGODB_ROOT_USER")}}"#,
    r#" {{json .}}{{end}}{{end}}'"#
);
const ADDRESSES: &str = concat!(
    "container inspect --format ",
    "'{{range .NetworkSettings.Networks}}{{.IPAddress}} {{end}}'"
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    /// Engine state such as `running` or `exited`.
    pub state: String,
    /// Human wording of the state, with uptime and health.
    pub status: String,
    pub ports: String,
    /// Compose project, empty for standalone containers.
    pub project: String,
    pub service: String,
}

/// What Docker stores on a host. Sizes are in bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerUsage {
    /// The directory holding it all.
    pub root: String,
    pub images: Stored,
    pub containers: Stored,
    pub volumes: Stored,
    pub build_cache: Stored,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Stored {
    pub size: u64,
    /// The part no container uses.
    pub unused: u64,
}

/// A container identifier safe to place in a remote command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerId(String);

impl ContainerId {
    pub fn new(id: &str) -> Result<Self> {
        let valid = (12..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit());
        if valid {
            Ok(Self(id.to_owned()))
        } else {
            Err(Error::InvalidContainerId)
        }
    }
}

impl fmt::Display for ContainerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A container name safe to place in a remote command line. Unlike an
/// identifier, it stays the same when Compose creates the container again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct ContainerName(String);

impl ContainerName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ContainerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for ContainerName {
    type Error = Error;

    fn try_from(name: String) -> Result<Self> {
        let valid = name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
        if valid {
            Ok(Self(name))
        } else {
            Err(Error::InvalidContainerId)
        }
    }
}

/// What can be done to containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Start,
    Stop,
    Restart,
}

/// How this account reaches the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    Direct,
    Sudo,
}

impl Access {
    fn command(self, arguments: &str) -> String {
        match self {
            Self::Direct => format!("docker {arguments}"),
            // `-n` fails at once instead of waiting for a password.
            Self::Sudo => format!("sudo -n docker {arguments}"),
        }
    }
}

/// The Docker engine of one connected host.
#[derive(Default)]
pub(crate) struct Engine {
    access: OnceCell<Access>,
}

impl Engine {
    pub async fn containers(&self, connection: &Connection) -> Result<Vec<Container>> {
        let access = self.access(connection).await?;
        let output = connection.exec(&access.command(LIST)).await?;
        ensure_success(&output)?;
        parse_list(&output.stdout)
    }

    pub async fn usage(&self, connection: &Connection) -> Result<DockerUsage> {
        let access = self.access(connection).await?;
        let root = connection.exec(&access.command(ROOT)).await?;
        ensure_success(&root)?;
        let usage = connection
            .exec_within(USAGE_TIMEOUT, &access.command(USAGE))
            .await?;
        ensure_success(&usage)?;
        Ok(DockerUsage {
            root: root.stdout.trim().to_owned(),
            ..parse_usage(&usage.stdout)?
        })
    }

    pub async fn control(
        &self,
        connection: &Connection,
        action: Action,
        containers: &[ContainerId],
    ) -> Result<()> {
        if containers.is_empty() {
            return Ok(());
        }
        let access = self.access(connection).await?;
        let verb = match action {
            Action::Start => "start",
            Action::Stop => "stop",
            Action::Restart => "restart",
        };
        let ids: Vec<_> = containers.iter().map(|id| id.0.as_str()).collect();
        let command = access.command(&format!("{verb} {}", ids.join(" ")));
        ensure_success(&connection.exec_within(ACTION_TIMEOUT, &command).await?)
    }

    /// Address of a running container, as seen from its host.
    pub async fn address(&self, connection: &Connection, name: &ContainerName) -> Result<String> {
        let access = self.access(connection).await?;
        let command = access.command(&format!("{ADDRESSES} {}", name.0));
        let output = connection.exec(&command).await?;
        ensure_success(&output)?;
        first_address(&output.stdout)
            .ok_or_else(|| Error::Docker(format!("{} is not running", name.0)))
    }

    /// Settings of running containers, from their environment, by name.
    pub async fn settings(
        &self,
        connection: &Connection,
        names: &[ContainerName],
    ) -> Result<HashMap<String, HashMap<String, String>>> {
        if names.is_empty() {
            return Ok(HashMap::new());
        }
        let access = self.access(connection).await?;
        let names: Vec<_> = names.iter().map(ContainerName::as_str).collect();
        let command = access.command(&format!("{SETTINGS} {}", names.join(" ")));
        let output = connection.exec(&command).await?;
        ensure_success(&output)?;
        Ok(parse_settings(&output.stdout))
    }

    /// Command following the logs of a container.
    pub async fn logs(&self, connection: &Connection, id: &ContainerId) -> Result<String> {
        let access = self.access(connection).await?;
        Ok(access.command(&format!("logs --follow --tail {LOG_LINES} {id}")))
    }

    /// Command opening the best shell a container has.
    pub async fn shell(&self, connection: &Connection, id: &ContainerId) -> Result<String> {
        let access = self.access(connection).await?;
        Ok(access.command(&format!(
            "exec -it {id} sh -c 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'"
        )))
    }

    async fn access(&self, connection: &Connection) -> Result<Access> {
        let access = self.access.get_or_try_init(|| async {
            let direct = connection.exec(&Access::Direct.command(PROBE)).await?;
            if direct.status == Some(0) {
                return Ok(Access::Direct);
            }
            if !direct.stderr.to_lowercase().contains("permission denied") {
                return Err(failure(&direct));
            }
            let sudo = connection.exec(&Access::Sudo.command(PROBE)).await?;
            ensure_success(&sudo)?;
            Ok(Access::Sudo)
        });
        access.await.copied()
    }
}

fn ensure_success(output: &Output) -> Result<()> {
    match output.status {
        Some(0) => Ok(()),
        _ => Err(failure(output)),
    }
}

fn failure(output: &Output) -> Error {
    let stderr = output.stderr.trim();
    let message = if output.status == Some(127) {
        "Docker is not installed on this host"
    } else if stderr.starts_with("sudo:") {
        "Docker needs sudo here, and sudo asks for a password"
    } else if stderr.is_empty() {
        "Docker did not answer"
    } else {
        stderr
    };
    Error::Docker(message.to_owned())
}

/// Stopped containers have an empty address, or the words "invalid IP".
fn first_address(stdout: &str) -> Option<String> {
    let addresses = stdout.split_whitespace();
    let mut valid = addresses.filter_map(|word| word.parse::<IpAddr>().ok());
    valid.next().map(|address| address.to_string())
}

/// Reads lines such as `/shop-db-1 "POSTGRES_USER=shop" "POSTGRES_DB=shop"`.
fn parse_settings(stdout: &str) -> HashMap<String, HashMap<String, String>> {
    let mut found = HashMap::new();
    for line in stdout.lines() {
        let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
        let Some(name) = name.strip_prefix('/') else {
            continue;
        };
        let values = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        let settings = values
            .map_while(std::result::Result::ok)
            .filter_map(|pair| {
                let (key, value) = pair.split_once('=')?;
                Some((key.to_owned(), value.to_owned()))
            })
            .collect();
        found.insert(name.to_owned(), settings);
    }
    found
}

fn parse_list(stdout: &str) -> Result<Vec<Container>> {
    stdout
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(line).map_err(unexpected))
        .collect()
}

fn parse_usage(stdout: &str) -> Result<DockerUsage> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Line {
        #[serde(rename = "Type")]
        kind: String,
        size: String,
        reclaimable: String,
    }

    let mut usage = DockerUsage::default();
    for line in stdout.lines().filter(|line| line.starts_with('{')) {
        let line: Line = serde_json::from_str(line).map_err(unexpected)?;
        let stored = Stored {
            size: parse_size(&line.size).unwrap_or(0),
            unused: parse_size(&line.reclaimable).unwrap_or(0),
        };
        match line.kind.as_str() {
            "Images" => usage.images = stored,
            "Containers" => usage.containers = stored,
            "Local Volumes" => usage.volumes = stored,
            "Build Cache" => usage.build_cache = stored,
            _ => {}
        }
    }
    Ok(usage)
}

/// Reads sizes such as `1.5GB` or `312MB (40%)`; Docker counts in thousands.
fn parse_size(text: &str) -> Option<u64> {
    let text = text.split_whitespace().next()?;
    let unit_start = text.find(|c: char| c.is_ascii_alphabetic())?;
    let (number, unit) = text.split_at(unit_start);
    let factor = match unit {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "PB" => 1e15,
        _ => return None,
    };
    let bytes = number.parse::<f64>().ok()? * factor;
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(bytes.round() as u64)
}

fn unexpected(error: serde_json::Error) -> Error {
    Error::Docker(format!("Unexpected answer from Docker: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(status: u32, stderr: &str) -> Output {
        Output {
            status: Some(status),
            stdout: String::new(),
            stderr: stderr.into(),
        }
    }

    #[test]
    fn parses_engine_output() {
        let line = r#"{"id":"0123456789ab","name":"web","image":"nginx","state":"running","status":"Up 2 hours","ports":"80/tcp","project":"site","service":"web"}"#;
        let containers = parse_list(&format!("motd noise\n{line}\n\n{line}\n")).unwrap();
        assert_eq!(containers.len(), 2);
        assert_eq!(containers[0].project, "site");
        assert!(parse_list("{broken").is_err());
    }

    #[test]
    fn reads_what_docker_stores() {
        let usage = parse_usage(concat!(
            r#"{"Active":"5","Reclaimable":"1.5GB (30%)","Size":"5GB","Type":"Images"}"#,
            "\n",
            r#"{"Active":"","Reclaimable":"312.4MB","Size":"312.4MB","Type":"Build Cache"}"#,
        ))
        .unwrap();
        let (gb, mb) = (1_000_000_000, 1_000_000);
        assert_eq!(usage.images.size, 5 * gb);
        assert_eq!(usage.images.unused, 3 * gb / 2);
        assert_eq!(usage.build_cache.size, 3124 * mb / 10);
        assert_eq!(usage.volumes, Stored::default());
        assert_eq!(parse_size("0B (0%)"), Some(0));
        assert_eq!(parse_size("14.2kB"), Some(14_200));
        assert_eq!(parse_size("N/A"), None);
    }

    #[test]
    fn rejects_identifiers_that_could_reach_the_shell() {
        assert!(ContainerId::new("0123456789abcdef").is_ok());
        for id in ["", "web", "0123456789ab; reboot", "$(reboot)aaaaaaa"] {
            assert!(ContainerId::new(id).is_err(), "{id}");
        }
    }

    #[test]
    fn rejects_names_that_could_reach_the_shell() {
        let name = |name: &str| ContainerName::try_from(name.to_owned());
        assert!(name("bookshop-web_1.old").is_ok());
        for wrong in ["", "-f", "a b", "a;reboot", "$(reboot)", "a,b"] {
            assert!(name(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn reads_the_settings_of_containers() {
        let settings = parse_settings(concat!(
            "/shop-db-1 \"POSTGRES_USER=shop\" \"POSTGRES_DB=a b=c\"\n",
            "/bare\n",
        ));
        assert_eq!(settings["shop-db-1"]["POSTGRES_USER"], "shop");
        assert_eq!(settings["shop-db-1"]["POSTGRES_DB"], "a b=c");
        assert!(settings["bare"].is_empty());
    }

    #[test]
    fn finds_the_address_of_a_container() {
        assert_eq!(
            first_address(" 172.18.0.4 10.0.0.2 \n").as_deref(),
            Some("172.18.0.4")
        );
        assert_eq!(first_address("invalid IP \n"), None);
    }

    #[test]
    fn explains_failures() {
        let text = |status, stderr| failure(&output(status, stderr)).to_string();
        assert!(text(127, "sh: docker: not found").contains("not installed"));
        assert!(text(1, "sudo: a password is required").contains("password"));
        assert_eq!(text(1, " boom \n"), "boom");
    }
}
