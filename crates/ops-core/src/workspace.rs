use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use crate::{
    Error, HostKeyStore, Prompter, Result,
    claude::{self, Launch, Started},
    connection::Connection,
    disk::{self, Disk},
    docker::{Action, Choice, Cleaned, Container, ContainerId, DockerUsage, Engine, Leftovers},
    files::{Document, Files, Folder, Part},
    local,
    project::{self, NewProject, Project},
    prompt::Absent,
    sessions::{self, Closing, SessionRef, Sessions},
    shell::{Screen, Shell, Size},
    ssh_config::{HostSettings, LocalUser, SshConfig},
    tmux::{self, NewWindow, Window, WindowRef},
    usage::{self, Usage},
    whereabouts,
};

pub type ShellId = u32;

/// What to run in a new terminal.
#[derive(Debug, Clone)]
pub enum Program {
    LoginShell,
    ContainerLogs(ContainerId),
    ContainerShell(ContainerId),
    TmuxWindow(WindowRef),
}

/// Whether someone can answer the questions asked while connecting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attendance {
    Attended,
    Unattended,
}

/// Hosts, their connections and the shells open on them.
///
/// Each host has at most one connection: opened by its first shell or tunnel,
/// shared by the next ones, and closed with the last.
pub struct Workspace {
    config_path: PathBuf,
    host_keys: HostKeyStore,
    prompter: Arc<dyn Prompter>,
    hosts: Mutex<HashMap<String, Arc<Slot>>>,
    shells: Mutex<HashMap<ShellId, OpenShell>>,
    next_shell: AtomicU32,
}

/// Where a host's connection is found while shells keep it alive. The lock is
/// held while connecting, so shells opened together share one connection.
type Slot = tokio::sync::Mutex<Weak<Link>>;

pub(crate) struct Link {
    pub connection: Connection,
    pub engine: Engine,
    files: Files,
    /// Held while files are copied: one copy at a time.
    pub transferring: tokio::sync::Mutex<()>,
    /// Held while a terminal opens: the host starts them in the same order.
    opening: tokio::sync::Mutex<()>,
}

struct OpenShell {
    shell: Shell,
    /// Nothing for a shell of this computer.
    place: Option<Place>,
}

/// What a shell runs on a host.
struct Place {
    /// Keeps the connection open.
    link: Arc<Link>,
    program: Program,
    /// On the host, once it was found.
    process: Option<u32>,
}

impl Workspace {
    pub fn new(config_path: PathBuf, host_keys: HostKeyStore, prompter: Arc<dyn Prompter>) -> Self {
        Self {
            config_path,
            host_keys,
            prompter,
            hosts: Mutex::default(),
            shells: Mutex::default(),
            next_shell: AtomicU32::new(1),
        }
    }

    /// Reads the SSH configuration afresh, so edits apply to the next shell.
    pub fn config(&self) -> Result<SshConfig> {
        SshConfig::load(&self.config_path, LocalUser::current())
    }

    pub async fn open_shell(
        &self,
        alias: &str,
        program: Program,
        size: Size,
        screen: impl Screen,
    ) -> Result<ShellId> {
        let link = self.connect(alias, &self.prompter).await?;
        let command = match &program {
            Program::LoginShell => None,
            Program::ContainerLogs(id) => Some(link.engine.logs(&link.connection, id).await?),
            Program::ContainerShell(id) => Some(link.engine.shell(&link.connection, id).await?),
            Program::TmuxWindow(at) => Some(tmux::view(*at)),
        };
        let _opening = link.opening.lock().await;
        let channel = link.connection.open_channel().await?;
        let shell = Shell::start(channel, command.as_deref(), size, screen).await?;
        let place = Place {
            link: link.clone(),
            program,
            process: None,
        };
        Ok(self.keep(shell, Some(place)))
    }

    /// Opens a shell of this computer.
    pub async fn open_local_shell(&self, size: Size, screen: impl Screen) -> Result<ShellId> {
        Ok(self.keep(local::start(size, screen).await?, None))
    }

    fn keep(&self, shell: Shell, place: Option<Place>) -> ShellId {
        let id = self.next_shell.fetch_add(1, Ordering::Relaxed);
        lock(&self.shells).insert(id, OpenShell { shell, place });
        id
    }

    pub fn write(&self, id: ShellId, bytes: Vec<u8>) {
        self.with_shell(id, |shell| shell.write(bytes));
    }

    pub fn resize(&self, id: ShellId, size: Size) {
        self.with_shell(id, |shell| shell.resize(size));
    }

    /// Reports output the terminal has finished rendering.
    pub fn rendered(&self, id: ShellId, bytes: usize) {
        self.with_shell(id, |shell| shell.rendered(bytes));
    }

    /// Ends a shell, and the connection with it if it was the last one.
    pub fn close_shell(&self, id: ShellId) {
        // Bound first so the shell is dropped once the lock is released.
        let closed = lock(&self.shells).remove(&id);
        drop(closed);
    }

    /// Ends every shell.
    pub fn close_shells(&self) {
        let closed = std::mem::take(&mut *lock(&self.shells));
        drop(closed);
    }

    /// Runs a script without a terminal, connecting if needed, and returns its
    /// exit status. Both output streams are delivered as they come.
    pub async fn run(
        &self,
        alias: &str,
        script: &str,
        attendance: Attendance,
        mut output: impl FnMut(&[u8]),
    ) -> Result<u32> {
        let link = self.link(alias, attendance).await?;
        link.connection
            .run(script, |_, bytes| output(bytes))
            .await?
            .ok_or(Error::Interrupted)
    }

    /// Measures how long a host takes to answer, over the existing connection.
    pub async fn ping(&self, alias: &str) -> Result<Duration> {
        self.connected(alias).await?.connection.ping().await
    }

    /// Lists containers over the existing connection; never opens one.
    pub async fn containers(&self, alias: &str) -> Result<Vec<Container>> {
        let link = self.connected(alias).await?;
        link.engine.containers(&link.connection).await
    }

    /// Starts, stops or restarts containers, and waits until it is done.
    pub async fn control_containers(
        &self,
        alias: &str,
        action: Action,
        containers: &[ContainerId],
    ) -> Result<()> {
        let link = self.connected(alias).await?;
        link.engine
            .control(&link.connection, action, containers)
            .await
    }

    /// Reads the disks of a host over the existing connection.
    pub async fn disks(&self, alias: &str) -> Result<Vec<Disk>> {
        let link = self.connected(alias).await?;
        disk::read(&link.connection.exec(disk::LIST).await?)
    }

    /// Reads the processor and memory of a host over the existing connection,
    /// or returns `None` when it does not run Linux.
    pub async fn usage(&self, alias: &str) -> Result<Option<Usage>> {
        let link = self.connected(alias).await?;
        let output = link.connection.exec(usage::READ).await?;
        // A command cut short says nothing about the system.
        if output.status.is_none() {
            return Err(Error::Interrupted);
        }
        Ok(usage::read(&output))
    }

    /// Asks Docker what it stores, over the existing connection. This makes
    /// it measure volumes, which takes a while on a busy host.
    pub async fn docker_usage(&self, alias: &str) -> Result<DockerUsage> {
        let link = self.connected(alias).await?;
        link.engine.usage(&link.connection).await
    }

    /// Lists what Docker could delete on a host, over the existing connection.
    /// As slow as [`Self::docker_usage`].
    pub async fn docker_leftovers(&self, alias: &str) -> Result<Leftovers> {
        let link = self.connected(alias).await?;
        link.engine.leftovers(&link.connection).await
    }

    /// Deletes the chosen images and build cache, over the existing connection,
    /// and says what became of each. This can take minutes.
    pub async fn clean_up_docker(&self, alias: &str, choice: &Choice) -> Result<Vec<Cleaned>> {
        let link = self.connected(alias).await?;
        link.engine.clean_up(&link.connection, choice).await
    }

    /// Lists the SSH sessions open on a host, over the existing connection.
    pub async fn sessions(&self, alias: &str) -> Result<Sessions> {
        let link = self.connected(alias).await?;
        sessions::list(&link.connection).await
    }

    /// Closes SSH sessions of a host, never ours, and says what became of each.
    /// With `force`, they are not given the time to end properly.
    pub async fn close_sessions(
        &self,
        alias: &str,
        sessions: &[SessionRef],
        force: bool,
    ) -> Result<Vec<Closing>> {
        let link = self.connected(alias).await?;
        sessions::close(&link.connection, sessions, force).await
    }

    /// Lists tmux windows over the existing connection, or returns `None` when
    /// the host has no tmux.
    pub async fn windows(&self, alias: &str) -> Result<Option<Vec<Window>>> {
        let link = self.connected(alias).await?;
        tmux::windows(&link.connection).await
    }

    /// Creates a tmux window that goes on without us.
    pub async fn create_window(&self, alias: &str, new: &NewWindow) -> Result<WindowRef> {
        let link = self.connected(alias).await?;
        tmux::create(&link.connection, &new.try_into()?).await
    }

    /// Ends a tmux window and what runs in it.
    pub async fn close_window(&self, alias: &str, at: WindowRef) -> Result<()> {
        let link = self.connected(alias).await?;
        tmux::close(&link.connection, at).await
    }

    /// Stops what runs in a tmux window and starts it again.
    pub async fn restart_window(&self, alias: &str, at: WindowRef) -> Result<()> {
        let link = self.connected(alias).await?;
        tmux::restart(&link.connection, at).await
    }

    /// Starts Claude Code in a tmux window.
    pub async fn launch_claude(&self, alias: &str, launch: &Launch) -> Result<Started> {
        let link = self.connected(alias).await?;
        claude::start(&link.connection, launch).await
    }

    /// Creates a project folder, ready to work in.
    pub async fn create_project(&self, alias: &str, new: &NewProject) -> Result<Project> {
        let link = self.connected(alias).await?;
        project::create(&link.connection, new).await
    }

    /// Lists a folder over the existing connection; the home directory when
    /// `path` is empty.
    pub async fn folder(&self, alias: &str, path: &str) -> Result<Folder> {
        let link = self.connected(alias).await?;
        link.files.folder(&link.connection, path).await
    }

    /// Reads a text file over the existing connection.
    pub async fn read_file(&self, alias: &str, path: &str, part: Part) -> Result<Document> {
        let link = self.connected(alias).await?;
        link.files.read(&link.connection, path, part).await
    }

    /// The folder a shell is in, or `None` when there is no telling: in a
    /// container, or on a host that does not run Linux.
    pub async fn whereabouts(&self, id: ShellId) -> Result<Option<String>> {
        let place = lock(&self.shells)
            .get(&id)
            .and_then(|open| open.place.as_ref())
            .map(|place| (place.link.clone(), place.program.clone(), place.process));
        let Some((link, program, process)) = place else {
            return Ok(None);
        };
        let folder = match program {
            Program::LoginShell => {
                if let Some(process) = process
                    && let Some(folder) = link.files.whereabouts(process).await
                {
                    return Ok(Some(folder).filter(|folder| folder.starts_with('/')));
                }
                let output = link.connection.exec(whereabouts::LIST).await?;
                self.locate(id, &link, &whereabouts::parse(&output.stdout))
            }
            Program::TmuxWindow(at) => {
                let command = whereabouts::of_window(at);
                let output = link.connection.exec(&command).await?;
                output.stdout.lines().last().map(str::to_owned)
            }
            Program::ContainerLogs(_) | Program::ContainerShell(_) => None,
        };
        Ok(folder.filter(|folder| folder.starts_with('/')))
    }

    fn locate(
        &self,
        id: ShellId,
        link: &Arc<Link>,
        terminals: &[whereabouts::Terminal],
    ) -> Option<String> {
        let mut shells = lock(&self.shells);
        let mut places: Vec<_> = shells
            .iter_mut()
            .filter(|(_, open)| !open.shell.is_over())
            .filter_map(|(id, open)| Some((*id, open.place.as_mut()?)))
            .filter(|(_, place)| Arc::ptr_eq(&place.link, link))
            .collect();
        places.sort_by_key(|(id, _)| *id);
        let mut known: Vec<_> = places.iter().map(|(_, place)| place.process).collect();
        whereabouts::identify(&mut known, terminals);
        for ((_, place), process) in places.iter_mut().zip(known) {
            place.process = process;
        }
        let (_, place) = places.iter().find(|(shell, _)| *shell == id)?;
        let terminal = terminals
            .iter()
            .find(|terminal| Some(terminal.process) == place.process)?;
        Some(terminal.folder.clone())
    }

    /// The connection to a host, opened if needed.
    pub(crate) async fn link(&self, alias: &str, attendance: Attendance) -> Result<Arc<Link>> {
        if attendance == Attendance::Attended {
            return self.connect(alias, &self.prompter).await;
        }
        let nobody: Arc<dyn Prompter> = Arc::new(Absent);
        let connecting = self.connect(alias, &nobody).await;
        connecting.map_err(|error| match error {
            Error::Cancelled => Error::Unattended(alias.to_owned()),
            error => error,
        })
    }

    pub(crate) async fn connected(&self, alias: &str) -> Result<Arc<Link>> {
        live(&*self.slot(alias).lock().await).ok_or_else(|| Error::NotConnected(alias.to_owned()))
    }

    async fn connect(&self, alias: &str, prompter: &Arc<dyn Prompter>) -> Result<Arc<Link>> {
        let slot = self.slot(alias);
        let mut slot = slot.lock().await;
        if let Some(link) = live(&slot) {
            return Ok(link);
        }
        let route = route(&self.config()?, alias)?;
        let link = Arc::new(Link {
            connection: Connection::open(route, &self.host_keys, prompter).await?,
            engine: Engine::default(),
            files: Files::default(),
            transferring: tokio::sync::Mutex::default(),
            opening: tokio::sync::Mutex::default(),
        });
        *slot = Arc::downgrade(&link);
        Ok(link)
    }

    fn slot(&self, alias: &str) -> Arc<Slot> {
        lock(&self.hosts)
            .entry(alias.to_owned())
            .or_default()
            .clone()
    }

    fn with_shell(&self, id: ShellId, action: impl FnOnce(&Shell)) {
        if let Some(open) = lock(&self.shells).get(&id) {
            action(&open.shell);
        }
    }
}

fn live(link: &Weak<Link>) -> Option<Arc<Link>> {
    link.upgrade().filter(|link| !link.connection.is_closed())
}

/// The hosts to go through, ending with `alias` itself.
fn route(config: &SshConfig, alias: &str) -> Result<Vec<HostSettings>> {
    let target = config.resolve(alias)?;
    let mut route = target
        .proxy_jump
        .iter()
        .map(|hop| config.resolve_jump(hop))
        .collect::<Result<Vec<_>>>()?;
    route.push(target);
    Ok(route)
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
