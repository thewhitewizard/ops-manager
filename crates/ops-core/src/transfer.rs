//! Copies of files between a host and this computer.
//!
//! A copy has its own SFTP session, so the files can still be browsed, and
//! keeps the connection to its host open until it is over. The copies of a host
//! wait for each other: servers only allow a few sessions on a connection.

use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::Duration,
};

use russh_sftp::client::{Config, SftpSession, error::Error as SftpError};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    Error, Result,
    files::{self, Kind},
    upload::{self, Unfinished},
    workspace::{Link, Workspace, lock},
};

pub type TransferId = u32;

pub(crate) const BUFFER_BYTES: usize = 256 * 1024;
/// Enough for a fast network. More would delay the shells on a slow one, as
/// what is on its way goes before their output.
const CONFIG: Config = Config {
    max_packet_len: 256 * 1024,
    max_concurrent_reads: 4,
    max_concurrent_writes: 32,
    max_write_packet_len: 32 * 1024,
    request_timeout_secs: 60,
};
/// Long enough to delete a file on a host that answers.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// Added to the name of what is not complete yet.
const PARTIAL: &str = "part";

/// Where to put what is downloaded.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "path", rename_all = "camelCase")]
pub enum Destination {
    /// In this folder, under a name that is free.
    Folder(PathBuf),
    /// At this very place, which the user agreed to replace.
    File(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Download,
    Upload,
}

/// What sending files would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub files: usize,
    pub bytes: u64,
    /// How many files and folders cannot be sent.
    pub skipped: u32,
    /// Files of the host, by path.
    pub replaced: Vec<String>,
}

/// A copy, as shown to the user.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub id: TransferId,
    pub alias: String,
    pub direction: Direction,
    pub name: String,
    /// In bytes. `total` is only an estimate when files change meanwhile.
    pub done: u64,
    pub total: u64,
    /// How many files and folders were left out.
    pub skipped: u32,
    pub state: State,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum State {
    /// For another copy of the same host.
    Waiting,
    Running,
    Finished,
    Failed {
        message: String,
    },
}

/// The copies of every host, until the user dismisses them.
pub struct Transfers {
    workspace: Arc<Workspace>,
    jobs: Mutex<BTreeMap<TransferId, Job>>,
    next: AtomicU32,
    tasks: TaskTracker,
}

struct Job {
    alias: String,
    direction: Direction,
    name: String,
    progress: Arc<Progress>,
    cancel: CancellationToken,
}

impl Job {
    /// The name of a finished download may have a number.
    fn final_name(&self) -> String {
        let result = lock(&self.progress.result);
        let name = result.as_deref().and_then(Path::file_name);
        name.map_or_else(|| self.name.clone(), |name| name.to_string_lossy().into())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub(crate) struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    skipped: AtomicU32,
    state: Mutex<State>,
    /// What was downloaded, once it is complete.
    result: Mutex<Option<PathBuf>>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            done: AtomicU64::default(),
            total: AtomicU64::default(),
            skipped: AtomicU32::default(),
            state: Mutex::new(State::Waiting),
            result: Mutex::default(),
        }
    }
}

impl Progress {
    pub fn skip(&self) {
        self.skipped.fetch_add(1, Ordering::Relaxed);
    }

    pub fn advance(&self, bytes: usize) {
        self.done.fetch_add(bytes as u64, Ordering::Relaxed);
    }
}

impl Transfers {
    pub fn new(workspace: Arc<Workspace>) -> Self {
        Self {
            workspace,
            jobs: Mutex::default(),
            next: AtomicU32::new(1),
            tasks: TaskTracker::new(),
        }
    }

    pub fn list(&self) -> Vec<Transfer> {
        let jobs = lock(&self.jobs);
        let describe = |(id, job): (&TransferId, &Job)| Transfer {
            id: *id,
            alias: job.alias.clone(),
            direction: job.direction,
            name: job.final_name(),
            done: job.progress.done.load(Ordering::Relaxed),
            total: job.progress.total.load(Ordering::Relaxed),
            skipped: job.progress.skipped.load(Ordering::Relaxed),
            state: lock(&job.progress.state).clone(),
        };
        jobs.iter().map(describe).collect()
    }

    /// Starts copying a file or a folder of a connected host.
    pub async fn download(&self, alias: &str, path: &str, to: Destination) -> Result<TransferId> {
        let link = self.workspace.connected(alias).await?;
        let progress = Arc::new(Progress::default());
        let cancel = CancellationToken::new();
        let path = path.to_owned();
        let job = Job {
            alias: alias.to_owned(),
            direction: Direction::Download,
            name: files::name(&path).to_owned(),
            progress: progress.clone(),
            cancel: cancel.clone(),
        };
        self.tasks.spawn(async move {
            let _turn = tokio::select! {
                turn = link.transferring.lock() => turn,
                () = cancel.cancelled() => return,
            };
            *lock(&progress.state) = State::Running;
            let copied = tokio::select! {
                copied = download(&link, &path, &to, &progress) => copied,
                () = cancel.cancelled() => return,
            };
            let copied = copied.map(|place| *lock(&progress.result) = Some(place));
            progress.settle(copied, &link);
        });
        Ok(self.keep(job))
    }

    /// Looks at what sending files to a folder of a connected host would do.
    pub async fn preview(&self, alias: &str, sources: &[PathBuf], folder: &str) -> Result<Preview> {
        let link = self.workspace.connected(alias).await?;
        let session = files::start(&link.connection, CONFIG).await?;
        let plan = upload::plan(&session, sources, folder).await?;
        Ok(Preview {
            files: plan.files,
            bytes: plan.bytes,
            skipped: plan.skipped,
            replaced: plan.replaced,
        })
    }

    /// Starts sending files and folders. Fails if it would replace anything
    /// that is not in `approved`.
    pub async fn upload(
        &self,
        alias: &str,
        sources: Vec<PathBuf>,
        folder: &str,
        approved: Vec<String>,
    ) -> Result<TransferId> {
        let link = self.workspace.connected(alias).await?;
        let progress = Arc::new(Progress::default());
        let cancel = CancellationToken::new();
        let name = match &*sources {
            [source] => source.file_name().unwrap_or_default().to_string_lossy(),
            sources => format!("{} items", sources.len()).into(),
        };
        let job = Job {
            alias: alias.to_owned(),
            direction: Direction::Upload,
            name: name.into_owned(),
            progress: progress.clone(),
            cancel: cancel.clone(),
        };
        let folder = folder.to_owned();
        self.tasks.spawn(async move {
            let _turn = tokio::select! {
                turn = link.transferring.lock() => turn,
                () = cancel.cancelled() => return,
            };
            *lock(&progress.state) = State::Running;
            let session = tokio::select! {
                started = files::start(&link.connection, CONFIG) => started,
                () = cancel.cancelled() => return,
            };
            let session = match session {
                Ok(session) => session,
                Err(error) => return progress.settle(Err(error), &link),
            };
            let unfinished = Unfinished::default();
            let send = async {
                let plan = upload::plan(&session, &sources, &folder).await?;
                progress.total.store(plan.bytes, Ordering::Relaxed);
                progress.skipped.store(plan.skipped, Ordering::Relaxed);
                plan.run(&session, &approved, &progress, &unfinished).await
            };
            let sent = tokio::select! {
                sent = send => sent,
                () = cancel.cancelled() => Err(Error::Cancelled),
            };
            unfinished.delete(&session).await;
            progress.settle(sent, &link);
        });
        Ok(self.keep(job))
    }

    fn keep(&self, job: Job) -> TransferId {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        lock(&self.jobs).insert(id, job);
        id
    }

    /// Where a finished download is on this computer.
    pub fn result(&self, id: TransferId) -> Option<PathBuf> {
        lock(&lock(&self.jobs).get(&id)?.progress.result).clone()
    }

    /// Forgets a copy, and stops it if it is not over.
    pub fn remove(&self, id: TransferId) {
        // Bound first so the job is dropped once the lock is released.
        let removed = lock(&self.jobs).remove(&id);
        drop(removed);
    }

    /// Stops every copy, and waits until what is incomplete is deleted.
    pub async fn close(&self) {
        let removed = std::mem::take(&mut *lock(&self.jobs));
        drop(removed);
        self.tasks.close();
        let _ = timeout(CLOSE_TIMEOUT, self.tasks.wait()).await;
        self.tasks.reopen();
    }
}

impl Progress {
    fn settle(&self, copied: Result<()>, link: &Link) {
        *lock(&self.state) = match copied {
            Ok(()) => State::Finished,
            Err(error) => {
                // What SFTP says of it would not help.
                let lost = link.connection.is_closed();
                let error = if lost { Error::Interrupted } else { error };
                State::Failed {
                    message: error.to_string(),
                }
            }
        };
    }
}

/// Something to create on this computer, under the place of the copy.
struct Item {
    from: String,
    to: PathBuf,
    folder: bool,
}

async fn download(
    link: &Link,
    path: &str,
    to: &Destination,
    progress: &Progress,
) -> Result<PathBuf> {
    let session = files::start(&link.connection, CONFIG).await?;
    let attributes = session.metadata(path).await;
    let attributes = attributes.map_err(|error| unreadable(&error, path))?;
    let kind = files::kind(&attributes);
    if kind == Kind::Other {
        return Err(Error::File(format!("“{path}” is not a file")));
    }
    let (folder, name) = match to {
        Destination::Folder(folder) => (folder.clone(), local_name(files::name(path))),
        Destination::File(file) => {
            let folder = file.parent().unwrap_or(Path::new("")).to_owned();
            let name = file.file_name().unwrap_or_default();
            (folder, name.to_string_lossy().into_owned())
        }
    };
    fs::create_dir_all(&folder).map_err(|error| unwritable(&error, &folder))?;
    let partial = Partial::create(&folder, &name, kind)?;
    if kind == Kind::Folder {
        for item in contents(&session, path, progress).await? {
            let to = partial.0.join(&item.to);
            if item.folder {
                fs::create_dir(&to).map_err(|error| unwritable(&error, &to))?;
            } else {
                match fetch(&session, &item.from, &to, progress).await {
                    Err(Failure::Denied(_)) => progress.skip(),
                    fetched => fetched?,
                }
            }
        }
    } else {
        progress.total.store(attributes.len(), Ordering::Relaxed);
        fetch(&session, path, &partial.0, progress).await?;
    }
    partial.keep(&folder, &name, matches!(to, Destination::File(_)))
}

/// Everything in a folder, each folder before what it holds.
async fn contents(session: &SftpSession, root: &str, progress: &Progress) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let mut waiting = vec![(root.to_owned(), PathBuf::new())];
    while let Some((folder, place)) = waiting.pop() {
        let entries = match session.read_dir(folder.as_str()).await {
            Ok(entries) => entries,
            Err(SftpError::Status(_)) if folder != root => {
                progress.skip();
                continue;
            }
            Err(error) => return Err(unreadable(&error, &folder)),
        };
        let mut names = Names::default();
        for entry in entries {
            let name = entry.file_name().to_string();
            let from = files::join(&folder, &name);
            let mut attributes = entry.metadata();
            let link = attributes.is_symlink();
            if link {
                attributes = session.metadata(from.as_str()).await.unwrap_or_default();
            }
            let kind = files::kind(&attributes);
            // A link to a folder may lead back here.
            if kind == Kind::Other || (link && kind == Kind::Folder) {
                progress.skip();
                continue;
            }
            let to = place.join(names.take(&local_name(&name)));
            let folder = kind == Kind::Folder;
            if folder {
                waiting.push((from.clone(), to.clone()));
            } else {
                let size = attributes.len();
                progress.total.fetch_add(size, Ordering::Relaxed);
            }
            items.push(Item { from, to, folder });
        }
    }
    Ok(items)
}

enum Failure {
    /// The server refused this file: others may be fine.
    Denied(Error),
    Fatal(Error),
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Denied(error) | Failure::Fatal(error) => error,
        }
    }
}

async fn fetch(
    session: &SftpSession,
    from: &str,
    to: &Path,
    progress: &Progress,
) -> std::result::Result<(), Failure> {
    let mut remote = session.open(from).await.map_err(|error| match error {
        SftpError::Status(_) => Failure::Denied(unreadable(&error, from)),
        error => Failure::Fatal(unreadable(&error, from)),
    })?;
    let unwritable = |error: io::Error| Failure::Fatal(unwritable(&error, to));
    let mut local = tokio::fs::File::create(to).await.map_err(unwritable)?;
    let mut buffer = vec![0; BUFFER_BYTES];
    loop {
        let read = remote.read(&mut buffer).await;
        let read = read.map_err(|error| {
            Failure::Fatal(Error::File(format!("“{from}” could not be read: {error}")))
        })?;
        if read == 0 {
            break;
        }
        local.write_all(&buffer[..read]).await.map_err(unwritable)?;
        progress.advance(read);
    }
    local.flush().await.map_err(unwritable)?;
    let _ = remote.close().await;
    Ok(())
}

/// What is being downloaded. Deleted unless it is kept.
struct Partial(PathBuf);

impl Partial {
    /// Reserves a place next to where the copy will be.
    fn create(folder: &Path, name: &str, kind: Kind) -> Result<Self> {
        let name = format!("{name}.{PARTIAL}");
        for count in 0.. {
            let path = folder.join(numbered(&name, count));
            let created = if kind == Kind::Folder {
                fs::create_dir(&path)
            } else {
                fs::File::create_new(&path).map(drop)
            };
            match created {
                Ok(()) => return Ok(Self(path)),
                Err(_) if path.exists() => {}
                Err(error) => return Err(unwritable(&error, &path)),
            }
        }
        unreachable!("a number is free")
    }

    /// Gives its name to a complete copy, or one that is free.
    fn keep(mut self, folder: &Path, name: &str, replace: bool) -> Result<PathBuf> {
        /// Two copies must not find the same name free.
        static NAMING: Mutex<()> = Mutex::new(());
        let _naming = lock(&NAMING);
        let mut path = folder.join(name);
        for count in 1.. {
            if replace || fs::symlink_metadata(&path).is_err() {
                break;
            }
            path = folder.join(numbered(name, count));
        }
        fs::rename(&self.0, &path).map_err(|error| unwritable(&error, &path))?;
        self.0 = PathBuf::new();
        Ok(path)
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if self.0.as_os_str().is_empty() {
            return;
        }
        let removed = if self.0.is_dir() {
            fs::remove_dir_all(&self.0)
        } else {
            fs::remove_file(&self.0)
        };
        if let Err(error) = removed {
            tracing::warn!("{} could not be removed: {error}", self.0.display());
        }
    }
}

/// The names given in a folder. Here, case may not tell two files apart.
#[derive(Default)]
struct Names(HashSet<String>);

impl Names {
    fn take(&mut self, name: &str) -> String {
        (0..)
            .map(|count| numbered(name, count))
            .find(|name| self.0.insert(name.to_lowercase()))
            .unwrap_or_default()
    }
}

/// `notes.txt`, then `notes (1).txt`.
fn numbered(name: &str, count: u32) -> String {
    if count == 0 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem} ({count}).{extension}"),
        _ => format!("{name} ({count})"),
    }
}

/// A name every system accepts, which cannot lead to another folder: names come
/// from the host, and `..\run.bat` is a fine one there.
fn local_name(name: &str) -> String {
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
    let allowed = |symbol: char| !symbol.is_control() && !r#"<>:"/\|?*"#.contains(symbol);
    let replace = |symbol| if allowed(symbol) { symbol } else { '_' };
    let mut safe: String = name.chars().map(replace).collect();
    let kept = safe.trim_end_matches(['.', ' ']).len();
    safe.truncate(kept);
    let stem = safe.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_lowercase();
    let port = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
    let numbered = port.is_some_and(|port| port.chars().count() == 1);
    if safe.is_empty() || numbered || DEVICES.contains(&&*stem) {
        safe.insert(0, '_');
    }
    safe
}

pub(crate) fn unreadable(error: &SftpError, path: &str) -> Error {
    Error::File(match error {
        SftpError::Status(status) => {
            files::explain(status.status_code, &status.error_message, path)
        }
        error => format!("“{path}” could not be read: {error}"),
    })
}

fn unwritable(error: &io::Error, path: &Path) -> Error {
    Error::File(format!("Cannot write “{}”: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_in_their_folder() {
        for (name, expected) in [
            ("notes.txt", "notes.txt"),
            (".env", ".env"),
            ("à faire.txt", "à faire.txt"),
            ("..", "_"),
            ("", "_"),
            (r"..\..\run.bat", ".._.._run.bat"),
            ("C:evil", "C_evil"),
            ("2026-12-14T10:00?.log", "2026-12-14T10_00_.log"),
            ("trailing. .", "trailing"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1.log", "_com1.log"),
            ("common.log", "common.log"),
            ("a\nb", "a_b"),
        ] {
            assert_eq!(local_name(name), expected, "{name:?}");
        }
    }

    #[test]
    fn taken_names_get_a_number() {
        assert_eq!(numbered("a.txt", 0), "a.txt");
        assert_eq!(numbered("a.txt", 2), "a (2).txt");
        assert_eq!(numbered(".env", 1), ".env (1)");
        assert_eq!(numbered("Makefile", 1), "Makefile (1)");
        let mut names = Names::default();
        let taken = ["README", "readme", "Readme"].map(|name| names.take(name));
        assert_eq!(taken, ["README", "readme (1)", "Readme (2)"]);
    }

    #[test]
    fn incomplete_copies_are_deleted() {
        let folder = tempfile::tempdir().unwrap();
        let names = || {
            let entries = fs::read_dir(folder.path()).unwrap();
            let mut names: Vec<_> = entries.map(|it| it.unwrap().file_name()).collect();
            names.sort();
            names
        };
        let partial = Partial::create(folder.path(), "a.txt", Kind::File).unwrap();
        let other = Partial::create(folder.path(), "a.txt", Kind::File).unwrap();
        assert_eq!(names(), ["a.txt (1).part", "a.txt.part"]);
        drop(other);
        for _ in 0..2 {
            let partial = Partial::create(folder.path(), "a.txt", Kind::File).unwrap();
            partial.keep(folder.path(), "a.txt", false).unwrap();
        }
        partial.keep(folder.path(), "a.txt", true).unwrap();
        assert_eq!(names(), ["a (1).txt", "a.txt"]);
    }
}
