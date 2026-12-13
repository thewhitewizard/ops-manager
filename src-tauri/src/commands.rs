//! Commands the interface can call. Each one is a thin wrapper over the core.

use ops_core::{
    Error, Program, ShellId, Workspace,
    docker::{Container, ContainerId},
    shell::{Exit, Screen, Size},
    ssh_config::HostSummary,
};
use serde::{Deserialize, Serialize, Serializer};
use tauri::{
    State,
    ipc::{Channel, InvokeResponseBody},
};

use crate::questions::{Questions, Reply};

type Result<T> = std::result::Result<T, CommandError>;

/// An error as the interface sees it.
#[derive(Debug)]
pub struct CommandError(Error);

impl From<Error> for CommandError {
    fn from(error: Error) -> Self {
        Self(error)
    }
}

impl Serialize for CommandError {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Payload {
            message: String,
            cancelled: bool,
        }
        Payload {
            message: self.0.to_string(),
            cancelled: matches!(self.0, Error::Cancelled),
        }
        .serialize(serializer)
    }
}

#[derive(Serialize)]
pub struct HostList {
    hosts: Vec<HostSummary>,
    warnings: Vec<String>,
}

#[tauri::command]
pub fn list_hosts(workspace: State<Workspace>) -> Result<HostList> {
    let config = workspace.config()?;
    Ok(HostList {
        hosts: config.hosts(),
        warnings: config.warnings().to_vec(),
    })
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ProgramRequest {
    LoginShell,
    ContainerLogs { container: String },
    ContainerShell { container: String },
}

impl TryFrom<ProgramRequest> for Program {
    type Error = Error;

    fn try_from(request: ProgramRequest) -> std::result::Result<Self, Error> {
        Ok(match request {
            ProgramRequest::LoginShell => Self::LoginShell,
            ProgramRequest::ContainerLogs { container } => {
                Self::ContainerLogs(ContainerId::new(&container)?)
            }
            ProgramRequest::ContainerShell { container } => {
                Self::ContainerShell(ContainerId::new(&container)?)
            }
        })
    }
}

/// Sends output as raw bytes and the exit as JSON, on one ordered channel.
struct ChannelScreen(Channel<InvokeResponseBody>);

impl Screen for ChannelScreen {
    fn output(&mut self, bytes: Vec<u8>) {
        let _ = self.0.send(InvokeResponseBody::Raw(bytes));
    }

    fn exited(&mut self, exit: Exit) {
        if let Ok(json) = serde_json::to_string(&exit) {
            let _ = self.0.send(InvokeResponseBody::Json(json));
        }
    }
}

#[tauri::command]
pub async fn open_shell(
    workspace: State<'_, Workspace>,
    alias: String,
    program: ProgramRequest,
    cols: u32,
    rows: u32,
    screen: Channel<InvokeResponseBody>,
) -> Result<ShellId> {
    let size = Size { cols, rows };
    let program = program.try_into()?;
    Ok(workspace
        .open_shell(&alias, program, size, ChannelScreen(screen))
        .await?)
}

#[tauri::command]
pub fn write_shell(workspace: State<Workspace>, id: ShellId, data: String) {
    workspace.write(id, data.into_bytes());
}

#[tauri::command]
pub fn resize_shell(workspace: State<Workspace>, id: ShellId, cols: u32, rows: u32) {
    workspace.resize(id, Size { cols, rows });
}

#[tauri::command]
pub fn acknowledge_output(workspace: State<Workspace>, id: ShellId, bytes: usize) {
    workspace.rendered(id, bytes);
}

#[tauri::command]
pub fn close_shell(workspace: State<Workspace>, id: ShellId) {
    workspace.close_shell(id);
}

#[tauri::command]
pub async fn list_containers(
    workspace: State<'_, Workspace>,
    alias: String,
) -> Result<Vec<Container>> {
    Ok(workspace.containers(&alias).await?)
}

#[tauri::command]
pub fn answer_question(questions: State<Questions>, id: u32, reply: Reply) {
    questions.answer(id, reply);
}
