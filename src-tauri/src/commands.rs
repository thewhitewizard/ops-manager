//! Commands the interface can call. Each one is a thin wrapper over the core.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use ops_core::{
    Error, Program, ShellId, Workspace,
    alerts::Alerts,
    assistant::{Assistant, Outcome},
    broadcast::{Answer, BroadcastId, Broadcasts},
    checks::{self, Check, CheckId, Checks},
    claude::{Launch, Started},
    commands::{CommandId, Commands, SavedCommand},
    database::{
        Candidate, Column, Database, DatabaseId, Databases, Name, Object, ObjectKind, Opened,
        Outcome as QueryOutcome, Password, Schema, SessionId,
    },
    disk::Disk,
    docker::{Action, Choice, Cleaned, Container, ContainerId, DockerUsage, Leftovers},
    favorites::{Favorite, Favorites},
    files::{Document, Folder, Part},
    local::{self, Computer},
    project::{NewProject, Project},
    routines::{Routine, RoutineId, Routines, Run, Status},
    script::{self, Syntax},
    sessions::{Closing, SessionRef, Sessions},
    shell::{Exit, Screen, Size},
    ssh_config::HostSummary,
    tmux::{NewWindow, Window, WindowRef},
    transfer::{Destination, Preview, Transfer, TransferId, Transfers},
    tunnel::{Target, Tunnel, TunnelId, Tunnels},
    usage::Usage,
};
use serde::{Deserialize, Serialize, Serializer};
use tauri::{
    AppHandle, State, WebviewWindow,
    ipc::{Channel, InvokeResponseBody},
};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;

use crate::{
    Downloads,
    questions::{Questions, Reply},
};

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
            /// Whether a database wants a password, or another one.
            login: bool,
        }
        Payload {
            message: self.0.to_string(),
            cancelled: matches!(self.0, Error::Cancelled),
            login: matches!(self.0, Error::DatabaseLogin(_)),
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
pub fn list_hosts(workspace: State<Arc<Workspace>>) -> Result<HostList> {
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
    TmuxWindow(WindowRef),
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
            ProgramRequest::TmuxWindow(at) => Self::TmuxWindow(at),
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
    workspace: State<'_, Arc<Workspace>>,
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
pub async fn open_local_shell(
    workspace: State<'_, Arc<Workspace>>,
    cols: u32,
    rows: u32,
    screen: Channel<InvokeResponseBody>,
) -> Result<ShellId> {
    let size = Size { cols, rows };
    Ok(workspace
        .open_local_shell(size, ChannelScreen(screen))
        .await?)
}

#[tauri::command]
pub fn describe_computer() -> Computer {
    Computer::current()
}

#[tauri::command]
pub fn write_shell(workspace: State<Arc<Workspace>>, id: ShellId, data: String) {
    workspace.write(id, data.into_bytes());
}

#[tauri::command]
pub fn resize_shell(workspace: State<Arc<Workspace>>, id: ShellId, cols: u32, rows: u32) {
    workspace.resize(id, Size { cols, rows });
}

#[tauri::command]
pub fn acknowledge_output(workspace: State<Arc<Workspace>>, id: ShellId, bytes: usize) {
    workspace.rendered(id, bytes);
}

#[tauri::command]
pub fn close_shell(workspace: State<Arc<Workspace>>, id: ShellId) {
    workspace.close_shell(id);
}

#[tauri::command]
pub async fn list_containers(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
) -> Result<Vec<Container>> {
    Ok(workspace.containers(&alias).await?)
}

#[tauri::command]
pub async fn control_containers(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    action: Action,
    containers: Vec<String>,
) -> Result<()> {
    let ids: std::result::Result<Vec<_>, Error> =
        containers.iter().map(|id| ContainerId::new(id)).collect();
    Ok(workspace.control_containers(&alias, action, &ids?).await?)
}

#[tauri::command]
pub fn list_tunnels(tunnels: State<Tunnels>) -> Vec<Tunnel> {
    tunnels.list()
}

#[tauri::command]
pub async fn open_tunnel(
    tunnels: State<'_, Tunnels>,
    alias: String,
    target: Target,
) -> Result<Tunnel> {
    Ok(tunnels.open(&alias, target).await?)
}

#[tauri::command]
pub async fn close_tunnel(tunnels: State<'_, Tunnels>, id: TunnelId) -> Result<()> {
    tunnels.close(id);
    Ok(())
}

#[tauri::command]
pub fn list_databases(databases: State<Databases>) -> Result<Vec<Database>> {
    Ok(databases.list()?)
}

#[tauri::command]
pub fn save_database(
    databases: State<Databases>,
    database: Database,
    password: Password,
) -> Result<DatabaseId> {
    Ok(databases.save(database, password)?)
}

#[tauri::command]
pub fn delete_database(databases: State<Databases>, id: DatabaseId) -> Result<()> {
    Ok(databases.delete(id)?)
}

/// Says which server answered.
#[tauri::command]
pub async fn test_database(
    databases: State<'_, Databases>,
    database: Database,
    password: Option<String>,
) -> Result<String> {
    Ok(databases.test(&database, password).await?)
}

#[tauri::command]
pub async fn find_databases(
    databases: State<'_, Databases>,
    alias: String,
) -> Result<Vec<Candidate>> {
    Ok(databases.candidates(&alias).await?)
}

#[tauri::command]
pub async fn open_database(
    databases: State<'_, Databases>,
    id: DatabaseId,
    password: Option<String>,
) -> Result<Opened> {
    Ok(databases.open(id, password).await?)
}

#[tauri::command]
pub fn close_database(databases: State<Databases>, session: SessionId) {
    databases.close(session);
}

#[tauri::command]
pub async fn run_sql(
    databases: State<'_, Databases>,
    session: SessionId,
    sql: String,
) -> Result<QueryOutcome> {
    Ok(databases.run(session, &sql).await?)
}

#[tauri::command]
pub async fn cancel_sql(databases: State<'_, Databases>, session: SessionId) -> Result<()> {
    Ok(databases.cancel(session).await?)
}

#[tauri::command]
pub async fn list_schemas(
    databases: State<'_, Databases>,
    session: SessionId,
) -> Result<Vec<Schema>> {
    Ok(databases.schemas(session).await?)
}

#[tauri::command]
pub async fn list_names(databases: State<'_, Databases>, session: SessionId) -> Result<Vec<Name>> {
    Ok(databases.names(session).await?)
}

#[tauri::command]
pub async fn list_objects(
    databases: State<'_, Databases>,
    session: SessionId,
    schema: String,
) -> Result<Vec<Object>> {
    Ok(databases.objects(session, &schema).await?)
}

#[tauri::command]
pub async fn list_columns(
    databases: State<'_, Databases>,
    session: SessionId,
    object: u32,
) -> Result<Vec<Column>> {
    Ok(databases.columns(session, object).await?)
}

#[tauri::command]
pub async fn object_definition(
    databases: State<'_, Databases>,
    session: SessionId,
    object: u32,
    kind: ObjectKind,
) -> Result<String> {
    Ok(databases.definition(session, object, kind).await?)
}

#[tauri::command]
pub fn list_favorites(favorites: State<Favorites>) -> Result<Vec<Favorite>> {
    Ok(favorites.list()?)
}

#[tauri::command]
pub fn save_favorite(favorites: State<Favorites>, favorite: Favorite) -> Result<()> {
    Ok(favorites.save(favorite)?)
}

#[tauri::command]
pub fn delete_favorite(favorites: State<Favorites>, alias: String, target: Target) -> Result<()> {
    Ok(favorites.delete(&alias, &target)?)
}

/// Milliseconds the host takes to answer.
#[tauri::command]
pub async fn ping_host(workspace: State<'_, Arc<Workspace>>, alias: String) -> Result<f64> {
    Ok(workspace.ping(&alias).await?.as_secs_f64() * 1000.0)
}

#[tauri::command]
pub async fn read_usage(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
) -> Result<Option<Usage>> {
    Ok(workspace.usage(&alias).await?)
}

#[tauri::command]
pub async fn list_disks(
    workspace: State<'_, Arc<Workspace>>,
    alerts: State<'_, Arc<Alerts>>,
    alias: String,
) -> Result<Vec<Disk>> {
    let disks = workspace.disks(&alias).await?;
    alerts.disks_read(&alias, &disks);
    Ok(disks)
}

#[tauri::command]
pub async fn docker_usage(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
) -> Result<DockerUsage> {
    Ok(workspace.docker_usage(&alias).await?)
}

#[tauri::command]
pub async fn docker_leftovers(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
) -> Result<Leftovers> {
    Ok(workspace.docker_leftovers(&alias).await?)
}

#[tauri::command]
pub async fn clean_up_docker(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    choice: Choice,
) -> Result<Vec<Cleaned>> {
    Ok(workspace.clean_up_docker(&alias, &choice).await?)
}

#[tauri::command]
pub async fn list_sessions(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
) -> Result<Sessions> {
    Ok(workspace.sessions(&alias).await?)
}

#[tauri::command]
pub async fn close_sessions(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    sessions: Vec<SessionRef>,
    force: bool,
) -> Result<Vec<Closing>> {
    Ok(workspace.close_sessions(&alias, &sessions, force).await?)
}

#[tauri::command]
pub async fn list_windows(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
) -> Result<Option<Vec<Window>>> {
    Ok(workspace.windows(&alias).await?)
}

#[tauri::command]
pub async fn create_window(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    window: NewWindow,
) -> Result<WindowRef> {
    Ok(workspace.create_window(&alias, &window).await?)
}

#[tauri::command]
pub async fn close_window(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    at: WindowRef,
) -> Result<()> {
    Ok(workspace.close_window(&alias, at).await?)
}

#[tauri::command]
pub async fn restart_window(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    at: WindowRef,
) -> Result<()> {
    Ok(workspace.restart_window(&alias, at).await?)
}

#[tauri::command]
pub async fn launch_claude(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    launch: Launch,
) -> Result<Started> {
    Ok(workspace.launch_claude(&alias, &launch).await?)
}

#[tauri::command]
pub async fn create_project(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    project: NewProject,
) -> Result<Project> {
    Ok(workspace.create_project(&alias, &project).await?)
}

#[tauri::command]
pub async fn list_folder(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    path: String,
) -> Result<Folder> {
    Ok(workspace.folder(&alias, &path).await?)
}

#[tauri::command]
pub async fn read_file(
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    path: String,
    part: Part,
) -> Result<Document> {
    Ok(workspace.read_file(&alias, &path, part).await?)
}

/// Asks where to put a file, or in which folder to put a folder.
#[tauri::command]
pub async fn choose_destination(
    window: WebviewWindow,
    downloads: State<'_, Downloads>,
    name: String,
    folder: bool,
) -> Result<Option<Destination>> {
    let dialog = window.dialog().file().set_parent(&window);
    let dialog = dialog.set_directory(&downloads.0);
    let path = |chosen: FilePath| chosen.into_path().ok();
    Ok(if folder {
        let chosen = dialog.blocking_pick_folder().and_then(path);
        chosen.map(Destination::Folder)
    } else {
        let chosen = dialog.set_file_name(name).blocking_save_file();
        chosen.and_then(path).map(Destination::File)
    })
}

/// Downloads to the usual folder of this computer, unless told otherwise.
#[tauri::command]
pub async fn download(
    transfers: State<'_, Transfers>,
    downloads: State<'_, Downloads>,
    alias: String,
    path: String,
    destination: Option<Destination>,
) -> Result<TransferId> {
    let destination = destination.unwrap_or_else(|| Destination::Folder(downloads.0.clone()));
    Ok(transfers.download(&alias, &path, destination).await?)
}

/// Asks which files, or which folders, to send.
#[tauri::command]
pub async fn choose_sources(window: WebviewWindow, folders: bool) -> Vec<PathBuf> {
    let dialog = window.dialog().file().set_parent(&window);
    let chosen = if folders {
        dialog.blocking_pick_folders()
    } else {
        dialog.blocking_pick_files()
    };
    let paths = chosen.unwrap_or_default().into_iter();
    paths.filter_map(|path| path.into_path().ok()).collect()
}

#[tauri::command]
pub async fn preview_upload(
    transfers: State<'_, Transfers>,
    alias: String,
    sources: Vec<PathBuf>,
    folder: String,
) -> Result<Preview> {
    Ok(transfers.preview(&alias, &sources, &folder).await?)
}

/// `approved` lists the files of the host the user agreed to replace.
#[tauri::command]
pub async fn upload(
    transfers: State<'_, Transfers>,
    alias: String,
    sources: Vec<PathBuf>,
    folder: String,
    approved: Vec<String>,
) -> Result<TransferId> {
    Ok(transfers.upload(&alias, sources, &folder, approved).await?)
}

#[tauri::command]
pub fn list_transfers(transfers: State<Transfers>) -> Vec<Transfer> {
    transfers.list()
}

#[tauri::command]
pub fn remove_transfer(transfers: State<Transfers>, id: TransferId) {
    transfers.remove(id);
}

/// Shows what was downloaded in the file manager.
#[tauri::command]
pub fn reveal_transfer(app: AppHandle, transfers: State<Transfers>, id: TransferId) -> Result<()> {
    if let Some(path) = transfers.result(id) {
        app.opener()
            .reveal_item_in_dir(path)
            .map_err(|error| Error::Io(std::io::Error::other(error)))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn locate_shell(
    workspace: State<'_, Arc<Workspace>>,
    id: ShellId,
) -> Result<Option<String>> {
    Ok(workspace.whereabouts(id).await?)
}

#[tauri::command]
pub fn answer_question(questions: State<Questions>, id: u32, reply: Reply) {
    questions.answer(id, reply);
}

/// A saved command and the variables to ask for.
#[derive(Serialize)]
pub struct ListedCommand {
    #[serde(flatten)]
    command: SavedCommand,
    variables: Vec<String>,
}

#[tauri::command]
pub fn list_commands(commands: State<Commands>) -> Result<Vec<ListedCommand>> {
    let list = commands.list()?.into_iter().map(|command| ListedCommand {
        variables: command.variables(),
        command,
    });
    Ok(list.collect())
}

#[tauri::command]
pub fn save_command(commands: State<Commands>, command: SavedCommand) -> Result<CommandId> {
    Ok(commands.save(command)?)
}

#[tauri::command]
pub fn delete_command(commands: State<Commands>, id: CommandId) -> Result<()> {
    Ok(commands.delete(id)?)
}

#[tauri::command]
pub fn script_variables(script: String) -> Vec<String> {
    script::variables(&script)
}

#[tauri::command]
/// `local` scripts are for the shell of this computer, others for a host.
pub fn render_script(script: String, values: HashMap<String, String>, local: bool) -> String {
    let syntax = if local { local::SYNTAX } else { Syntax::Posix };
    script::render(&script, &values, syntax)
}

#[tauri::command]
pub fn list_checks(checks: State<Arc<Checks>>) -> Result<Vec<checks::Status>> {
    Ok(checks.list()?)
}

#[tauri::command]
pub fn save_check(checks: State<Arc<Checks>>, check: Check) -> Result<CheckId> {
    Ok(checks.save(check)?)
}

#[tauri::command]
pub fn delete_check(checks: State<Arc<Checks>>, id: CheckId) -> Result<()> {
    Ok(checks.delete(id)?)
}

#[tauri::command]
pub fn enable_check(checks: State<Arc<Checks>>, id: CheckId, enabled: bool) -> Result<()> {
    Ok(checks.enable(id, enabled)?)
}

#[tauri::command]
pub async fn run_check(checks: State<'_, Arc<Checks>>, id: CheckId) -> Result<()> {
    Ok(checks.run_now(id).await?)
}

#[tauri::command]
pub fn list_routines(routines: State<Arc<Routines>>) -> Result<Vec<Status>> {
    Ok(routines.list()?)
}

#[tauri::command]
pub fn save_routine(routines: State<Arc<Routines>>, routine: Routine) -> Result<RoutineId> {
    Ok(routines.save(routine)?)
}

#[tauri::command]
pub fn delete_routine(routines: State<Arc<Routines>>, id: RoutineId) -> Result<()> {
    Ok(routines.delete(id)?)
}

#[tauri::command]
pub fn enable_routine(routines: State<Arc<Routines>>, id: RoutineId, enabled: bool) -> Result<()> {
    Ok(routines.enable(id, enabled)?)
}

#[tauri::command]
pub async fn run_routine(routines: State<'_, Arc<Routines>>, id: RoutineId) -> Result<()> {
    Ok(routines.run_now(id).await?)
}

#[tauri::command]
pub fn list_runs(routines: State<Arc<Routines>>, id: RoutineId) -> Result<Vec<Run>> {
    Ok(routines.runs(id)?)
}

#[tauri::command]
pub async fn read_output(routines: State<'_, Arc<Routines>>, run: u32) -> Result<String> {
    Ok(routines.output(run)?)
}

#[tauri::command]
pub fn open_results(app: AppHandle, routines: State<Arc<Routines>>, id: RoutineId) -> Result<()> {
    let folder = routines.folder(id)?.display().to_string();
    app.opener()
        .open_path(folder, None::<&str>)
        .map_err(|error| Error::Io(std::io::Error::other(error)))?;
    Ok(())
}

/// Resolves to the whole reply, also sent on `text` as it is written.
#[tauri::command]
pub async fn ask_assistant(
    assistant: State<'_, Assistant>,
    alias: String,
    message: String,
    fresh: bool,
    text: Channel<String>,
) -> Result<String> {
    let reply = assistant.ask(&alias, &message, fresh, |piece| {
        let _ = text.send(piece.to_owned());
    });
    Ok(reply.await?)
}

/// Runs a command the user approved in the assistant.
#[tauri::command]
pub async fn run_suggestion(
    assistant: State<'_, Assistant>,
    workspace: State<'_, Arc<Workspace>>,
    alias: String,
    script: String,
) -> Result<Outcome> {
    Ok(assistant.run(&workspace, &alias, &script).await?)
}

/// Runs a command on one of the hosts of a broadcast.
#[tauri::command]
pub async fn broadcast(
    broadcasts: State<'_, Broadcasts>,
    workspace: State<'_, Arc<Workspace>>,
    id: BroadcastId,
    alias: String,
    script: String,
) -> Result<Answer> {
    Ok(broadcasts.run(&workspace, id, &alias, &script).await?)
}

#[tauri::command]
pub fn stop_broadcast(broadcasts: State<Broadcasts>, id: BroadcastId) {
    broadcasts.stop(id);
}

#[tauri::command]
pub async fn stop_assistant(assistant: State<'_, Assistant>, alias: String) -> Result<()> {
    Ok(assistant.stop(&alias).await?)
}

#[tauri::command]
pub fn forget_assistant(assistant: State<Assistant>, alias: String) {
    assistant.forget(&alias);
}
