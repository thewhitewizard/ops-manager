//! SSH sessions open on a host: who holds them, since when, and how to close
//! those that were forgotten.
//!
//! OpenSSH runs one process for each connection once its user is logged in. It
//! is titled `sshd: user@pts/0`, or `sshd-session: user@pts/0` since version
//! 9.8. What runs in the connection are the children of that process.

use std::{net::IpAddr, time::Duration};

use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    connection::{Connection, Output},
};

/// The remote command waits for sessions to end, so it takes longer than most.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(40);

/// What both commands need. Programs may run this with any login shell: there
/// is no single quote inside, and lines are joined before they are sent.
///
/// `look 12` reads when a process started and who its parent is. `titled 12`
/// tells whether it is a session, leaving out the main `sshd`, the parents that
/// belong to root (`[priv]`) and the children that serve files.
const SHARED: &str = r#"
look() {
    { read -r s < /proc/$1/stat; } 2>/dev/null || return 1;
    set -- ${s##*) };
    state=$1 parent=$2 tty=$5 front=$6 started=${20};
};
titled() {
    n= t=;
    { read -r n < /proc/$1/comm; read -r t < /proc/$1/cmdline; } 2>/dev/null;
    case "$n" in sshd|sshd-session) ;; *) return 1 ;; esac;
    case "$t" in "sshd: "*|"sshd-session: "*) t=${t#*: } ;; *) return 1 ;; esac;
    case "$t" in ""|/*|*"["*|*@internal-sftp*) return 1 ;; esac;
};
"#;

/// Prints one line for each fact, told apart by their first letter:
/// - `L`: the uptime of the host and the length of its ticks, when it runs Linux
/// - `O`: the process of our own connection
/// - `S`: a session, when it started, whether we may close it, its title
/// - `C`: a program in a session: in a terminal (with when it was last used),
///   serving files, or something else
/// - `A`: the address a session comes from
/// - `W`: a line of `who`
/// - `K`: what `sshd_config` says of keepalives, `K ?` for what cannot be read
///
/// Of the environment of a program, only `SSH_CONNECTION` is taken.
const LIST: &str = r#"
[ "$(uname -s)" = Linux ] || exit 0;
read -r up rest < /proc/uptime;
echo "L ${up%%.*} $(getconf CLK_TCK 2>/dev/null || echo 100) $(date +%s)";
echo "O $PPID";
all=" " root=;
for d in /proc/[0-9]*; do
    p=${d#/proc/};
    titled $p && look $p || continue;
    all="$all$p ";
    may=1;
    if ! kill -0 $p 2>/dev/null; then
        [ -n "$root" ] || root=$(sudo -n kill -0 $p 2>/dev/null && echo 1 || echo 0);
        may=$root;
    fi;
    printf "S %s %s %s %s\n" $p $started $may "$t";
done;
for d in /proc/[0-9]*; do
    p=${d#/proc/};
    look $p || continue;
    [ $p != $$ ] || continue;
    case "$all" in *" $parent "*) ;; *) continue ;; esac;
    a=$({ tr "\000" "\n" < $d/environ | grep "^SSH_CONNECTION="; } 2>/dev/null);
    a=${a#*=};
    [ -z "$a" ] || printf "A %s %s\n" $parent "${a%% *}";
    c= n=;
    { read -r c < $d/cmdline; read -r n < $d/comm; } 2>/dev/null;
    if [ "$tty" != 0 ]; then
        { read -r n < /proc/$front/comm; } 2>/dev/null;
        used=$(stat -c %X /dev/pts/$(( (tty & 255) | ((tty >> 12) & 1048320) )) 2>/dev/null);
        printf "C %s T %s %s\n" $parent "${used:--}" "$n";
    else
        case "$c" in
            *sftp-server*|*internal-sftp*) echo "C $parent F" ;;
            *) printf "C %s X %s\n" $parent "$n" ;;
        esac;
    fi;
done;
[ -z "$SSH_CONNECTION" ] || echo "A $PPID ${SSH_CONNECTION%% *}";
LC_ALL=C who 2>/dev/null | while read -r w; do printf "W %s\n" "$w"; done;
e=/etc/ssh/sshd_config;
[ -r $e ] && echo "K" || echo "K ?";
[ ! -d $e.d ] || [ -r $e.d ] || echo "K ?";
for f in $e $e.d/*.conf; do
    [ -e $f ] || continue;
    [ -r $f ] || echo "K ?";
    grep -iE "^[[:space:]]*(ClientAliveInterval|Include)[[:space:]=]" $f 2>/dev/null
        | while read -r k; do printf "K %s\n" "$k"; done;
done
"#;

/// Closes the sessions in `$w`, such as `12:3400 15:4100`, with the signal `$k`.
///
/// Our own connection is looked for before anything is closed. The rest is
/// checked again right before the signal: the number may belong to something
/// else by now.
const CLOSE: &str = r#"
for i in $w; do [ ${i%:*} != $PPID ] || { echo own; exit; }; done;
same() { look ${1%:*} && [ "$started" = ${1#*:} ] && [ "$state" != Z ]; };
sent= left=;
for i in $w; do
    p=${i%:*};
    if titled $p && same $i; then
        if kill -$k $p 2>/dev/null || sudo -n kill -$k $p 2>/dev/null; then
            sent="$sent $i";
        elif same $i; then
            echo "$p denied";
        else
            echo "$p closed";
        fi;
    else
        echo "$p gone";
    fi;
done;
for n in 1 2 3 4 5 6; do
    left=;
    for i in $sent; do ! same $i || left="$left $i"; done;
    [ -n "$left" ] || break;
    [ $n = 6 ] || sleep 1;
done;
for i in $sent; do
    case "$left " in *" $i "*) echo "${i%:*} stayed" ;; *) echo "${i%:*} closed" ;; esac;
done
"#;

/// A session, told apart from a later one whose process has the same number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRef {
    pub process: u32,
    /// In ticks since the host started.
    pub started: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Session {
    #[serde(flatten)]
    pub at: SessionRef,
    pub user: String,
    /// Where it comes from, when the host tells: it often does not for files,
    /// as `sftp-server` hides its environment.
    pub address: Option<String>,
    /// Seconds since it was opened.
    pub age: u64,
    /// Seconds since its terminals were last used.
    pub idle: Option<u64>,
    /// What runs in the foreground of each of its terminals.
    pub terminals: Vec<String>,
    /// Whether it serves files.
    pub files: bool,
    /// What else runs in it, without a terminal.
    pub commands: Vec<String>,
    /// Whether Ops Manager itself is connected through it.
    pub own: bool,
    /// Whether we have the rights to close it.
    pub closable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sessions {
    /// The oldest first.
    pub sessions: Vec<Session>,
    /// Whether the host is known to keep sessions whose client vanished: its
    /// configuration can be read, and sets no `ClientAliveInterval`.
    pub kept_forever: bool,
}

/// What became of a session that was to be closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fate {
    Closed,
    /// It is still there in spite of the signal.
    Stayed,
    /// It had ended before, or its number belongs to something else: nothing
    /// was done.
    Gone,
    /// It belongs to someone else.
    Denied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Closing {
    pub process: u32,
    pub fate: Fate,
}

/// `exec` keeps `sshd` as the parent, which is how we know our own connection.
fn command(parts: &[&str]) -> String {
    let lines: Vec<_> = parts
        .iter()
        .flat_map(|part| part.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    format!("exec sh -c '{}'", lines.join(" "))
}

pub(crate) async fn list(connection: &Connection) -> Result<Sessions> {
    parse(&connection.exec(&command(&[SHARED, LIST])).await?)
}

/// Asks sessions to end, or ends them at once when `force` is set, then says
/// what became of each. Refuses to close anything when ours is among them.
pub(crate) async fn close(
    connection: &Connection,
    sessions: &[SessionRef],
    force: bool,
) -> Result<Vec<Closing>> {
    if sessions.is_empty() {
        return Ok(Vec::new());
    }
    let command = closing(sessions, force);
    let output = connection.exec_within(CLOSE_TIMEOUT, &command).await?;
    parse_closing(&output, sessions)
}

fn closing(sessions: &[SessionRef], force: bool) -> String {
    let targets: Vec<_> = sessions
        .iter()
        .map(|at| format!("{}:{}", at.process, at.started))
        .collect();
    let signal = if force { "KILL" } else { "TERM" };
    let what = format!("w=\"{}\" k={signal};", targets.join(" "));
    command(&[SHARED, &what, CLOSE])
}

fn parse(output: &Output) -> Result<Sessions> {
    let facts = |letter: char| {
        output.stdout.lines().filter_map(move |line| {
            let rest = line.strip_prefix(letter)?;
            rest.strip_prefix(' ').or(rest.is_empty().then_some(""))
        })
    };
    if output.status.is_none() {
        return Err(Error::Interrupted);
    }
    let clock = facts('L')
        .find_map(Clock::parse)
        .ok_or_else(|| Error::Sessions("Only hosts that run Linux tell their sessions".into()))?;
    let own: Option<u32> = facts('O').find_map(|process| process.parse().ok());
    let mut sessions: Vec<_> = facts('S')
        .filter_map(|fact| parse_session(fact, &clock, own))
        .collect();
    // Without it, nothing would keep the user from closing it.
    if !sessions.iter().any(|(session, _)| session.own) {
        return Err(Error::Sessions(
            "The SSH server of this host does not tell its sessions: only OpenSSH does".into(),
        ));
    }
    for (session, terminals) in &mut sessions {
        let process = session.at.process;
        for program in facts('C').filter_map(|fact| of(fact, process)) {
            add_program(session, program, &clock);
        }
        session.address = facts('A')
            .filter_map(|fact| of(fact, process))
            .find_map(parse_address)
            .or_else(|| facts('W').find_map(|line| parse_who(line, &session.user, terminals)));
    }
    let mut sessions: Vec<_> = sessions.into_iter().map(|(session, _)| session).collect();
    sessions.sort_by_key(|session| (session.at.started, session.at.process));
    Ok(Sessions {
        sessions,
        kept_forever: keeps_forever(facts('K')),
    })
}

struct Clock {
    uptime: u64,
    ticks: u64,
    now: u64,
}

impl Clock {
    fn parse(fact: &str) -> Option<Self> {
        let mut numbers = fact.split(' ').map(str::parse);
        let mut next = || numbers.next()?.ok();
        Some(Self {
            uptime: next()?,
            ticks: next().filter(|ticks| *ticks > 0)?,
            now: next()?,
        })
    }
}

/// What a fact says when it is about this process.
fn of(fact: &str, process: u32) -> Option<&str> {
    let (about, rest) = fact.split_once(' ')?;
    (about.parse() == Ok(process)).then_some(rest)
}

/// A session, and the names of its terminals.
fn parse_session<'a>(
    fact: &'a str,
    clock: &Clock,
    own: Option<u32>,
) -> Option<(Session, Vec<&'a str>)> {
    let mut fields = fact.splitn(4, ' ');
    let process = fields.next()?.parse().ok()?;
    let started: u64 = fields.next()?.parse().ok()?;
    let closable = fields.next()? == "1";
    let title = fields.next()?.trim();
    let (user, terminals) = parse_title(title);
    let own = own == Some(process);
    Some((
        Session {
            at: SessionRef { process, started },
            user: user.to_owned(),
            address: None,
            age: clock.uptime.saturating_sub(started / clock.ticks),
            idle: None,
            terminals: Vec::new(),
            files: false,
            commands: Vec::new(),
            own,
            closable: closable && !own,
        },
        terminals,
    ))
}

/// Reads `user@pts/0,pts/1`, `user@notty`, or `user` alone, for a connection
/// that only carries tunnels. The name of a user may have an `@` too.
fn parse_title(title: &str) -> (&str, Vec<&str>) {
    let is_terminal = |name: &str| name.starts_with("pts/") || name.starts_with("tty");
    match title.rsplit_once('@') {
        Some((user, "notty")) => (user, Vec::new()),
        Some((user, names)) if names.split(',').all(is_terminal) => {
            (user, names.split(',').collect())
        }
        _ => (title, Vec::new()),
    }
}

fn add_program(session: &mut Session, program: &str, clock: &Clock) {
    let (kind, rest) = program.split_once(' ').unwrap_or((program, ""));
    match kind {
        "T" => {
            let (used, name) = rest.split_once(' ').unwrap_or((rest, ""));
            session.terminals.push(name.to_owned());
            if let Ok(used) = used.parse() {
                let idle = clock.now.saturating_sub(used);
                session.idle = Some(session.idle.map_or(idle, |other| other.min(idle)));
            }
        }
        "F" => session.files = true,
        "X" => session.commands.push(rest.to_owned()),
        _ => {}
    }
}

fn parse_address(text: &str) -> Option<String> {
    let text = text.trim();
    // `fe80::1%eth0` comes from the local network.
    let address = text.split('%').next()?;
    address.parse::<IpAddr>().ok().map(|_| text.to_owned())
}

/// Reads `user pts/0 2026-12-18 10:00 (192.0.2.7)`, which may be missing or name
/// a local display instead.
fn parse_who(line: &str, user: &str, terminals: &[&str]) -> Option<String> {
    let mut fields = line.split_whitespace();
    let is_ours =
        fields.next() == Some(user) && fields.next().is_some_and(|name| terminals.contains(&name));
    let (_, origin) = line.trim_end().strip_suffix(')')?.split_once(" (")?;
    let is_remote = !origin.is_empty() && !origin.contains(|c: char| c.is_whitespace() || c == '(');
    (is_ours && is_remote && !origin.starts_with(':')).then(|| origin.to_owned())
}

/// Says no at the slightest doubt: something unreadable, files included from
/// elsewhere, or an interval set for some users only.
fn keeps_forever<'a>(mut facts: impl Iterator<Item = &'a str>) -> bool {
    let mut read = false;
    let silent = facts.all(|fact| {
        read = true;
        let fact = fact.split('#').next().unwrap_or_default();
        let mut words = fact
            .split(|c: char| c.is_whitespace() || c == '=')
            .filter(|word| !word.is_empty());
        match words.next().map(str::to_ascii_lowercase).as_deref() {
            None => true,
            Some("clientaliveinterval") => words
                .next()
                .is_some_and(|value| value.trim_matches('"') == "0"),
            Some("include") => words.all(|path| {
                path.trim_matches('"')
                    .trim_start_matches("/etc/ssh/")
                    .eq("sshd_config.d/*.conf")
            }),
            Some(_) => false,
        }
    });
    read && silent
}

fn parse_closing(output: &Output, asked: &[SessionRef]) -> Result<Vec<Closing>> {
    let lines = || output.stdout.lines();
    if lines().any(|line| line == "own") {
        return Err(Error::Sessions(
            "Ops Manager is connected through one of these sessions. Nothing was closed.".into(),
        ));
    }
    let fate_of = |process: u32| {
        lines().find_map(|line| match of(line, process)? {
            "closed" => Some(Fate::Closed),
            "stayed" => Some(Fate::Stayed),
            "gone" => Some(Fate::Gone),
            "denied" => Some(Fate::Denied),
            _ => None,
        })
    };
    asked
        .iter()
        .map(|&SessionRef { process, .. }| {
            let fate = fate_of(process).ok_or_else(|| {
                Error::Sessions("The host did not say what became of the sessions".into())
            })?;
            Ok(Closing { process, fate })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(stdout: &str) -> Output {
        Output {
            status: Some(0),
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    fn read(facts: &str) -> Sessions {
        parse(&output(&format!(
            "Welcome!\nL 100000 100 1800000000\nO 40\nS 40 9990000 1 deploy@notty\n{facts}"
        )))
        .unwrap()
    }

    #[test]
    fn reads_sessions_from_the_oldest() {
        let list = read(
            "S 30 500000 1 deploy@pts/0,pts/2\n\
             S 20 100000 0 ana@corp@pts/1\n\
             S 50 600000 1 deploy\n\
             C 30 T 1799999000 vim\n\
             C 30 T 1799999900 my prog\n\
             C 30 F\n\
             C 20 T - bash\n\
             C 40 X rsync\n\
             A 30 192.0.2.7\n\
             A 40 2001:db8::1\n\
             A 50 not-an-address\n",
        );
        let processes: Vec<_> = list.sessions.iter().map(|s| s.at.process).collect();
        assert_eq!(processes, [20, 30, 50, 40]);

        let [ana, deploy, tunnels, own] = &list.sessions[..] else {
            unreachable!()
        };
        assert_eq!((ana.user.as_str(), ana.closable), ("ana@corp", false));
        assert_eq!((ana.age, ana.idle), (99_000, None));
        assert_eq!(ana.address, None);

        assert_eq!(deploy.terminals, ["vim", "my prog"]);
        assert_eq!((deploy.idle, deploy.files), (Some(100), true));
        assert_eq!(deploy.address.as_deref(), Some("192.0.2.7"));

        assert_eq!((tunnels.user.as_str(), &tunnels.address), ("deploy", &None));
        assert!(tunnels.terminals.is_empty() && tunnels.commands.is_empty());

        assert!(own.own && !own.closable);
        assert_eq!(own.commands, ["rsync"]);
        assert_eq!(own.address.as_deref(), Some("2001:db8::1"));
    }

    #[test]
    fn asks_who_for_missing_addresses() {
        let from = |line: &str| {
            let facts = format!("S 30 5 0 ana@pts/1\nW {line}\n");
            read(&facts).sessions[0].address.clone()
        };
        let known = from("ana      pts/1        2026-12-18 10:00 (192.0.2.9)");
        assert_eq!(known.as_deref(), Some("192.0.2.9"));
        assert_eq!(from("ana pts/10 2026-12-18 10:00 (192.0.2.9)"), None);
        assert_eq!(from("bob pts/1 2026-12-18 10:00 (192.0.2.9)"), None);
        assert_eq!(from("ana pts/1 2026-12-18 10:00"), None);
        assert_eq!(from("ana pts/1 2026-12-18 10:00 (:0)"), None);
        assert_eq!(from("ana pts/1 2026-12-18 10:00 (tmux(77).%0)"), None);
    }

    #[test]
    fn warns_about_keepalives_only_when_sure() {
        let warns = |facts: &str| read(facts).kept_forever;
        assert!(warns("K\n"));
        assert!(warns("K\nK Include /etc/ssh/sshd_config.d/*.conf\n"));
        assert!(warns("K\nK ClientAliveInterval 0\n"));
        assert!(!warns("K\nK clientaliveinterval 60\n"));
        assert!(!warns("K\nK ClientAliveInterval=60\n"));
        assert!(!warns("K\nK ?\n"));
        assert!(!warns("K\nK Include /opt/ssh.conf\n"));
        assert!(!warns(""));
    }

    #[test]
    fn explains_hosts_it_cannot_read() {
        let text = |stdout: &str| parse(&output(stdout)).unwrap_err().to_string();
        assert!(text("").contains("Linux"));
        assert!(text("L 100 100 1800000000\nO 7\n").contains("OpenSSH"));
        let cut = Output {
            status: None,
            ..output("")
        };
        assert!(matches!(parse(&cut), Err(Error::Interrupted)));
    }

    #[test]
    fn never_closes_our_own_connection() {
        let asked = [SessionRef {
            process: 40,
            started: 1,
        }];
        assert!(parse_closing(&output("own\n"), &asked).is_err());
        // Silence is not success.
        assert!(parse_closing(&output(""), &asked).is_err());
    }

    #[test]
    fn says_what_became_of_each_session() {
        let asked = [1, 12, 3].map(|process| SessionRef {
            process,
            started: 9,
        });
        let closing = parse_closing(&output("12 gone\n3 stayed\n1 closed\n"), &asked).unwrap();
        let fates: Vec<_> = closing.iter().map(|closing| closing.fate).collect();
        assert_eq!(fates, [Fate::Closed, Fate::Gone, Fate::Stayed]);
    }

    #[test]
    fn the_commands_fit_in_single_quotes() {
        let at = SessionRef {
            process: 12,
            started: 3400,
        };
        let close = closing(&[at, at], true);
        assert!(close.contains(r#"w="12:3400 12:3400" k=KILL;"#));
        for text in [command(&[SHARED, LIST]), close] {
            let script = text.strip_prefix("exec sh -c '").unwrap();
            let script = script.strip_suffix('\'').unwrap();
            assert!(!script.contains(['\'', '\n']));
        }
    }
}
