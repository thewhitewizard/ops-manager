//! Just enough of tmux to answer Ops Manager: it remembers windows, but every
//! one of them is a plain shell.

use crate::{docker::Reply, files};

struct Window {
    session: u32,
    id: u32,
    kind: &'static str,
    command: &'static str,
    session_name: String,
    name: String,
    folder: String,
}

pub struct Tmux {
    windows: Vec<Window>,
    /// Last identifier given, to a session or to a window.
    last: u32,
}

impl Default for Tmux {
    fn default() -> Self {
        let window =
            |session, id, kind, command, session_name: &str, name: &str, folder: &str| Window {
                session,
                id,
                kind,
                command,
                session_name: session_name.into(),
                name: name.into(),
                folder: folder.into(),
            };
        let home = "/home/deploy/projects";
        let bookshop = format!("{home}/bookshop");
        Self {
            windows: vec![
                window(0, 0, "server", "2.1.34", "claude", "bookshop", &bookshop),
                window(
                    0,
                    1,
                    "conversation",
                    "2.1.34",
                    "claude",
                    "checkout-bug",
                    &bookshop,
                ),
                window(0, 2, "", "zsh", "claude", "zsh", "/home/deploy"),
                window(
                    1,
                    3,
                    "",
                    "cargo",
                    "nightly-build",
                    "cargo",
                    &format!("{home}/indexer"),
                ),
            ],
            last: 3,
        }
    }
}

impl Tmux {
    /// Answers a command line, or returns `None` when it is not about tmux.
    pub fn answer(&mut self, command: &str) -> Option<Reply> {
        if command.contains("gh repo create") {
            return Some(create_project(command));
        }
        if command.contains("command -v claude") {
            return Some(text(String::new()));
        }
        let start = command.find("tmux ")?;
        let arguments = &command[start..];
        Some(if arguments.contains(" list-windows ") {
            self.list()
        } else if arguments.contains(" display-message ") {
            // The folders of the windows are not in the demo project.
            text(format!("{}/api\n", files::PROJECT))
        } else if arguments.contains(" new-window -d ") || arguments.contains(" new-session -d ") {
            self.create(command)
        } else if let Some(id) = arguments.strip_prefix("tmux kill-window -t @") {
            self.windows.retain(|window| window.id.to_string() != id);
            text(String::new())
        } else if let Some(rest) = arguments.strip_prefix("tmux set-option -w -t @") {
            let mut words = rest.split(' ');
            let id = words.next()?;
            let window = self.windows.iter_mut().find(|w| w.id.to_string() == id)?;
            window.kind = match words.next_back()? {
                "server" => "server",
                _ => "conversation",
            };
            window.command = "2.1.34";
            text(String::new())
        } else if arguments.starts_with("tmux respawn-window ") {
            text(String::new())
        } else if let Some(rest) = arguments.strip_prefix("tmux list-panes -t @") {
            let id = rest.split(' ').next()?;
            if self
                .windows
                .iter()
                .any(|window| window.id.to_string() == id)
            {
                Reply::Shell
            } else {
                error("can't find window\n")
            }
        } else {
            error("unknown tmux command\n")
        })
    }

    fn list(&self) -> Reply {
        if self.windows.is_empty() {
            return error("no server running on /tmp/tmux-1000/default\n");
        }
        let line = |window: &Window| {
            format!(
                "${}<|>@{}<|>0<|>{}<|>{}<|>{}<|>{}<|>{}\n",
                window.session,
                window.id,
                window.kind,
                window.command,
                window.session_name,
                window.name,
                window.folder,
            )
        };
        text(self.windows.iter().map(line).collect())
    }

    fn create(&mut self, command: &str) -> Reply {
        let folder = word_after(command, "cd ").unwrap_or_default();
        if folder.contains("missing") {
            return error("bash: line 1: cd: /missing: No such file or directory\n");
        }
        self.last += 1;
        let id = self.last;
        let target = command
            .split_once("-t '$")
            .and_then(|(_, rest)| rest.split_once(':'))
            .and_then(|(session, _)| session.parse::<u32>().ok());
        let (session, session_name, name) = if let Some(session) = target {
            let Some(sibling) = self.windows.iter().find(|window| window.session == session) else {
                return error("can't find session\n");
            };
            let name = word_after(command, " -n ");
            (session, sibling.session_name.clone(), name)
        } else {
            let name = word_after(command, " -s ").unwrap_or_default();
            if self
                .windows
                .iter()
                .any(|window| window.session_name == name)
            {
                return error("duplicate session\n");
            }
            (id, name, word_after(command, " -n "))
        };
        self.windows.push(Window {
            session,
            id,
            kind: "",
            command: "bash",
            session_name,
            name: name.unwrap_or_else(|| "bash".into()),
            folder: folder.replacen('~', "/home/deploy", 1),
        });
        text(format!("${session} @{id}\n"))
    }
}

/// Answers for the script that creates projects, whose arguments come last.
fn create_project(command: &str) -> Reply {
    let mut arguments = command.trim_end_matches('\'').rsplit(' ');
    let visibility = arguments.next().unwrap_or_default();
    let parent = arguments.next().unwrap_or_default();
    let name = arguments.next().unwrap_or_default();
    if name == "bookshop" {
        return text("ops-manager:error:“bookshop” already exists\n".into());
    }
    let folder = format!("{}/{name}", parent.replacen('~', "/home/deploy", 1));
    let warning = match visibility {
        "public" => "ops-manager:warning:The project is ready, but GitHub failed: name taken\n",
        _ => "",
    };
    text(format!("ops-manager:folder:{folder}\n{warning}"))
}

/// The word following `marker`, without its quotes.
fn word_after(command: &str, marker: &str) -> Option<String> {
    let (_, rest) = command.split_once(marker)?;
    let mut quoted = false;
    let word = rest.chars().take_while(|&character| {
        quoted ^= character == '\'';
        quoted || character != ' '
    });
    Some(word.filter(|&character| character != '\'').collect())
}

fn text(text: String) -> Reply {
    Reply::Text { text, status: 0 }
}

fn error(text: &'static str) -> Reply {
    Reply::Error { text, status: 1 }
}
