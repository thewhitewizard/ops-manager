//! Claude Code in tmux windows, so that it goes on without a connection.

use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    connection::Connection,
    script::quote_word,
    tmux::{self, Creation, Destination, Window, WindowRef},
};

/// tmux session holding every Claude window.
const SESSION: &str = "claude";
const RESTART_DELAY_SECONDS: u32 = 5;

/// What to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Task {
    NewConversation,
    /// Goes on with the last conversation of the folder.
    Continue,
    /// Lets the user choose a past conversation in the terminal.
    Resume,
    /// Waits for conversations started from claude.ai or the mobile app.
    Server,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Launch {
    pub task: Task,
    pub folder: String,
    /// Named after the folder when empty.
    pub name: String,
    /// Whether a conversation can also be reached through Remote Control.
    pub remote_control: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Started {
    #[serde(flatten)]
    pub at: WindowRef,
    pub name: String,
}

pub(crate) async fn start(connection: &Connection, launch: &Launch) -> Result<Started> {
    let folder = launch.folder.trim();
    if folder.is_empty() {
        return Err(Error::Missing("a folder"));
    }
    let windows = tmux::windows(connection)
        .await?
        .ok_or_else(tmux::not_installed)?;
    // Through the user's own shell, as it knows where programs are.
    let probe = connection
        .exec(&in_user_shell("command -v claude >/dev/null"))
        .await?;
    if probe.status != Some(0) {
        return Err(Error::ClaudeMissing);
    }

    let siblings: Vec<_> = windows
        .iter()
        .filter(|window| window.session_name == SESSION)
        .collect();
    let name = free_name(&base_name(&launch.name, folder), &siblings);
    let at = tmux::create(
        connection,
        &Creation {
            destination: siblings
                .first()
                .map_or(Destination::NewSession(SESSION), |window| {
                    Destination::Session(window.at.session)
                }),
            name: &name,
            folder,
            command: Some(&command(launch, &name)),
        },
    )
    .await?;
    let kind = match launch.task {
        Task::Server => "server",
        Task::NewConversation | Task::Continue | Task::Resume => "conversation",
    };
    tmux::set_kind(connection, at, kind).await?;
    Ok(Started { at, name })
}

/// The command line of a window.
fn command(launch: &Launch, name: &str) -> String {
    let name = quote_word(name);
    let choice = match launch.task {
        Task::NewConversation => "",
        Task::Continue => " --continue",
        Task::Resume => " --resume",
        Task::Server => return in_user_shell(&format!("exec sh -c {}", quote_word(&serve(&name)))),
    };
    let option = match (launch.remote_control, launch.task) {
        (true, _) => format!(" --remote-control {name}"),
        (false, Task::NewConversation) => format!(" --name {name}"),
        // Past conversations keep their name.
        (false, _) => String::new(),
    };
    // Leaves a shell behind, to read what went wrong or to start again.
    in_user_shell(&format!("claude{choice}{option}; exec \"$SHELL\" -l"))
}

/// Serves the folder until the window is closed. Conversations get a git
/// worktree each where that is possible.
fn serve(name: &str) -> String {
    format!(
        "if git rev-parse --verify --quiet HEAD >/dev/null 2>&1; \
         then spawn=worktree; else spawn=same-dir; fi; \
         while true; do \
         claude remote-control --spawn \"$spawn\" --remote-control-session-name-prefix {name}; \
         echo; echo \"Remote Control stopped, starting again in {RESTART_DELAY_SECONDS} s\"; \
         sleep {RESTART_DELAY_SECONDS}; done"
    )
}

/// Runs a script with the environment of the user's terminals: commands sent
/// over SSH do not read the files that set it.
fn in_user_shell(script: &str) -> String {
    format!("exec \"$SHELL\" -lic {}", quote_word(script))
}

fn base_name(name: &str, folder: &str) -> String {
    let given = name.trim().trim_start_matches('-');
    if !given.is_empty() {
        return given.to_owned();
    }
    match folder.trim_end_matches('/').rsplit('/').next() {
        Some("" | "~") | None => "home".to_owned(),
        Some(last) => last.trim_start_matches('-').to_owned(),
    }
}

/// Adds a number to a name that is taken.
fn free_name(name: &str, windows: &[&Window]) -> String {
    let free = |candidate: &String| windows.iter().all(|window| window.name != *candidate);
    std::iter::once(name.to_owned())
        .chain((2..).map(|number| format!("{name}-{number}")))
        .find(free)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(task: Task, remote_control: bool) -> Launch {
        Launch {
            task,
            folder: "~/shop".into(),
            name: String::new(),
            remote_control,
        }
    }

    #[test]
    fn starts_conversations() {
        let text = |task, remote| command(&launch(task, remote), "it's");
        assert_eq!(
            in_user_shell("claude; exit"),
            r#"exec "$SHELL" -lic 'claude; exit'"#
        );
        assert!(text(Task::NewConversation, true).contains("claude --remote-control "));
        assert!(text(Task::NewConversation, false).contains("claude --name "));
        assert!(text(Task::Continue, false).contains("'claude --continue; "));
        assert!(text(Task::Resume, true).contains("claude --resume --remote-control "));
        assert!(text(Task::Server, true).contains("claude remote-control --spawn "));
    }

    #[test]
    fn names_windows_after_their_folder() {
        assert_eq!(base_name(" ", "~/projects/shop/"), "shop");
        assert_eq!(base_name("--fix", "~/shop"), "fix");
        assert_eq!(base_name("", "~"), "home");
        assert_eq!(base_name("", "/"), "home");
    }

    #[test]
    fn never_reuses_the_name_of_a_window() {
        let window = |name: &str| Window {
            at: WindowRef {
                session: 0,
                window: 0,
            },
            session_name: SESSION.into(),
            name: name.into(),
            command: String::new(),
            folder: String::new(),
            dead: false,
            kind: String::new(),
        };
        let (first, second) = (window("shop"), window("shop-2"));
        assert_eq!(free_name("shop", &[&first, &second]), "shop-3");
        assert_eq!(free_name("shop", &[&second]), "shop");
    }
}
