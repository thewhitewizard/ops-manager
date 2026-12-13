//! tmux windows of a host: programs that go on without a connection.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    connection::{Connection, Output},
    script,
};

/// Printable, as tmux replaces control characters in some locales.
const SEPARATOR: &str = "<|>";
/// `-u`: without it, accents are lost when the host sets no locale.
const LIST: &str = concat!(
    "tmux -u list-windows -a -F '#{session_id}<|>#{window_id}<|>#{pane_dead}<|>#{@cproj-kind}",
    "<|>#{pane_current_command}<|>#{session_name}<|>#{window_name}<|>#{pane_current_path}'"
);
/// Sessions that only exist to show a window in Ops Manager.
const VIEW_PREFIX: &str = "ops-manager-";

/// A tmux window, safe to place in a remote command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRef {
    pub session: u32,
    pub window: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    #[serde(flatten)]
    pub at: WindowRef,
    pub session_name: String,
    pub name: String,
    /// Program in the foreground.
    pub command: String,
    pub folder: String,
    /// Whether the program is over and its window kept.
    pub dead: bool,
    /// What `cproj` runs in it: `server`, `conversation`, or nothing.
    pub kind: String,
}

/// A window to create, in a session of its own unless one is given.
#[derive(Debug, Clone, Deserialize)]
pub struct NewWindow {
    pub session: Option<u32>,
    pub name: String,
    /// Home directory when empty.
    pub folder: String,
}

/// How to create a window.
pub(crate) struct Creation<'a> {
    pub destination: Destination<'a>,
    /// Left to tmux when empty.
    pub name: &'a str,
    /// Home directory when empty.
    pub folder: &'a str,
    /// The user's shell when missing.
    pub command: Option<&'a str>,
}

pub(crate) enum Destination<'a> {
    Session(u32),
    NewSession(&'a str),
}

impl<'a> TryFrom<&'a NewWindow> for Creation<'a> {
    type Error = Error;

    fn try_from(new: &'a NewWindow) -> Result<Self> {
        let name = new.name.trim();
        let (destination, name) = match new.session {
            Some(id) => (Destination::Session(id), name),
            None if name.is_empty() => return Err(Error::Missing("a name")),
            None => (Destination::NewSession(name), ""),
        };
        Ok(Self {
            destination,
            name,
            folder: new.folder.trim(),
            command: None,
        })
    }
}

/// Lists the windows of every session, or nothing when tmux is not installed.
pub(crate) async fn windows(connection: &Connection) -> Result<Option<Vec<Window>>> {
    parse_list(&connection.exec(LIST).await?)
}

pub(crate) async fn create(connection: &Connection, new: &Creation<'_>) -> Result<WindowRef> {
    let output = connection.exec(&creation(new)).await?;
    if output.status != Some(0) {
        return Err(failure(&output, new.folder));
    }
    let mut ids = output.stdout.split_whitespace();
    let session = ids.next().and_then(|id| parse_id(id, '$'));
    let window = ids.next().and_then(|id| parse_id(id, '@'));
    session
        .zip(window)
        .map(|(session, window)| WindowRef { session, window })
        .ok_or_else(|| Error::Tmux("tmux did not say which window it created".to_owned()))
}

pub(crate) async fn close(connection: &Connection, at: WindowRef) -> Result<()> {
    let command = format!("tmux kill-window -t @{}", at.window);
    let output = connection.exec(&command).await?;
    // Nothing is left to do for a window that ended in the meantime.
    if output.status == Some(0) || output.stderr.contains("can't find window") {
        Ok(())
    } else {
        Err(failure(&output, ""))
    }
}

/// Runs the command of a window again, stopping it first.
pub(crate) async fn restart(connection: &Connection, at: WindowRef) -> Result<()> {
    run(
        connection,
        &format!("tmux respawn-window -k -t @{}", at.window),
    )
    .await
}

/// Says what a window is for. `cproj` reads and writes the same option.
pub(crate) async fn set_kind(connection: &Connection, at: WindowRef, kind: &str) -> Result<()> {
    let command = format!("tmux set-option -w -t @{} @cproj-kind {kind}", at.window);
    run(connection, &command).await
}

async fn run(connection: &Connection, command: &str) -> Result<()> {
    let output = connection.exec(command).await?;
    match output.status {
        Some(0) => Ok(()),
        _ => Err(failure(&output, "")),
    }
}

pub(crate) fn not_installed() -> Error {
    Error::Tmux("tmux is not installed on this host".to_owned())
}

/// Command showing a window in a terminal.
///
/// Clients of a session all see the same window, so each terminal gets its own
/// session, sharing the windows of the original one. tmux deletes it as soon
/// as the terminal goes away; the windows stay.
pub(crate) fn view(at: WindowRef) -> String {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let WindowRef { session, window } = at;
    let view = format!("{VIEW_PREFIX}{unique:x}");
    // Checked first: tmux would create a new session for one that is gone.
    format!(
        "tmux list-panes -t @{window} >/dev/null && \
         exec tmux -u new-session -s {view} -t '${session}' \
         ';' set-option -t '={view}:' destroy-unattached on \
         ';' set-option -t '={view}:' status off \
         ';' select-window -t '={view}:@{window}'"
    )
}

fn creation(new: &Creation<'_>) -> String {
    let named = |flag, name: &str| {
        if name.is_empty() {
            String::new()
        } else {
            // tmux expands what follows a `#`.
            format!(" {flag} {}", script::quote_word(&name.replace('#', "##")))
        }
    };
    let destination = match new.destination {
        Destination::Session(id) => format!("new-window -d -t '${id}:'"),
        Destination::NewSession(name) => format!("new-session -d{}", named("-s", name)),
    };
    let command = new
        .command
        .map(|command| format!(" {}", script::quote_word(command)))
        .unwrap_or_default();
    format!(
        "cd {} && tmux -u {destination}{} -c \"$PWD\" -P -F '#{{session_id}} #{{window_id}}'{command}",
        folder_word(new.folder),
        named("-n", new.name),
    )
}

/// Quotes a folder, except for the `~` the remote shell has to replace.
fn folder_word(folder: &str) -> String {
    match folder.strip_prefix("~/") {
        _ if folder.is_empty() || folder == "~" => "~".to_owned(),
        Some("") => "~".to_owned(),
        Some(rest) => format!("~/{}", script::quote_word(rest)),
        // A leading dash would be an option.
        None if folder.starts_with('-') => script::quote_word(&format!("./{folder}")),
        None => script::quote_word(folder),
    }
}

fn parse_list(output: &Output) -> Result<Option<Vec<Window>>> {
    match output.status {
        Some(0) => {}
        Some(127) => return Ok(None),
        _ if is_idle(&output.stderr) => return Ok(Some(Vec::new())),
        _ => return Err(failure(output, "")),
    }
    let windows = output.stdout.lines().filter_map(parse_window);
    Ok(Some(
        windows
            .filter(|window| !window.session_name.starts_with(VIEW_PREFIX))
            .collect(),
    ))
}

/// Whether tmux failed only because it has no session: its server then stops.
fn is_idle(stderr: &str) -> bool {
    ["no server running", "error connecting to", "no sessions"]
        .iter()
        .any(|reason| stderr.contains(reason))
}

fn parse_window(line: &str) -> Option<Window> {
    let mut fields = line.splitn(8, SEPARATOR);
    let mut next = || fields.next();
    Some(Window {
        at: WindowRef {
            session: parse_id(next()?, '$')?,
            window: parse_id(next()?, '@')?,
        },
        dead: next()? == "1",
        kind: next()?.to_owned(),
        command: next()?.to_owned(),
        session_name: next()?.to_owned(),
        name: next()?.to_owned(),
        folder: next()?.to_owned(),
    })
}

fn parse_id(text: &str, prefix: char) -> Option<u32> {
    text.strip_prefix(prefix)?.parse().ok()
}

fn failure(output: &Output, folder: &str) -> Error {
    let stderr = output.stderr.trim();
    if output.status == Some(127) {
        return not_installed();
    }
    Error::Tmux(if stderr.contains("cd:") {
        format!("Cannot open the folder “{folder}”")
    } else if stderr.contains("duplicate session") {
        "A session already has this name".to_owned()
    } else if stderr.is_empty() {
        "tmux did not answer".to_owned()
    } else {
        stderr.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(status: u32, stdout: &str, stderr: &str) -> Output {
        Output {
            status: Some(status),
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    fn new(session: Option<u32>, name: &str, folder: &str) -> NewWindow {
        NewWindow {
            session,
            name: name.into(),
            folder: folder.into(),
        }
    }

    #[test]
    fn reads_windows_without_our_own_views() {
        let list = "motd noise\n\
            $0<|>@3<|>0<|>server<|>claude<|>claude<|>cockpit é<|>/srv/a b\n\
            $2<|>@3<|>0<|>server<|>claude<|>ops-manager-18f<|>cockpit é<|>/srv/a b\n\
            $1<|>@4<|>1<|><|>bash<|>build<|>bash<|>/root\n";
        let windows = parse_list(&output(0, list, "")).unwrap().unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!((windows[0].at.session, windows[0].at.window), (0, 3));
        assert_eq!(windows[0].name, "cockpit é");
        assert_eq!(windows[0].kind, "server");
        assert_eq!(windows[0].folder, "/srv/a b");
        assert!(windows[1].dead);
    }

    #[test]
    fn tells_a_missing_tmux_from_an_idle_one() {
        let missing = output(127, "", "bash: line 1: tmux: command not found");
        assert_eq!(parse_list(&missing).unwrap(), None);
        for reason in [
            "no server running on /tmp/tmux-1000/default",
            "error connecting to /tmp/tmux-1000/default (No such file or directory)",
        ] {
            let idle = parse_list(&output(1, "", reason)).unwrap();
            assert_eq!(idle, Some(Vec::new()));
        }
        assert!(parse_list(&output(1, "", "boom")).is_err());
    }

    #[test]
    fn creates_windows_with_names_and_folders_as_typed() {
        let text = |new: &NewWindow| creation(&new.try_into().unwrap());
        assert_eq!(
            text(&new(None, "it's #1", "~/my app")),
            r#"cd ~/'my app' && tmux -u new-session -d -s 'it'\''s ##1' -c "$PWD" -P -F '#{session_id} #{window_id}'"#
        );
        let window = text(&new(Some(2), "", ""));
        assert!(window.starts_with("cd ~ && tmux -u new-window -d -t '$2:' -c "));
        assert!(Creation::try_from(&new(None, " ", "")).is_err());
        assert_eq!(folder_word("/srv/$(reboot)"), "'/srv/$(reboot)'");
        assert_eq!(folder_word("-x"), "./-x");
    }

    #[test]
    fn explains_failures() {
        let text = |stderr| failure(&output(1, "", stderr), "/nope").to_string();
        assert!(text("bash: line 1: cd: /nope: No such file or directory").contains("“/nope”"));
        assert!(text("duplicate session: build").contains("already"));
        assert_eq!(text("boom\n"), "boom");
    }
}
