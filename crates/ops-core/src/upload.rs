//! Sends files of this computer to a host.
//!
//! What would be replaced is listed first, and nothing else ever is. A file is
//! written under another name and renamed once complete: a cut never leaves
//! half of it in the place of a good one.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use russh_sftp::{
    client::{SftpSession, error::Error as SftpError, fs::File},
    protocol::{FileAttributes, OpenFlags, StatusCode},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};

use crate::{
    Error, Result,
    files::{self, Kind},
    transfer::{BUFFER_BYTES, Progress, unreadable},
    workspace::lock,
};

const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
/// Only its owner can read a file until it has the permissions of the former one.
const PRIVATE: u32 = 0o600;
const PERMISSIONS: u32 = 0o7777;

/// What to create on the host, each folder before what it holds.
#[derive(Default)]
pub(crate) struct Plan {
    items: Vec<Item>,
    /// Files that are there already.
    pub replaced: Vec<String>,
    pub files: usize,
    pub bytes: u64,
    /// How many files and folders cannot be sent.
    pub skipped: u32,
}

struct Item {
    from: PathBuf,
    to: String,
    kind: Action,
    /// Whether it was found in a folder the user chose.
    nested: bool,
}

enum Action {
    CreateFolder,
    CreateFile,
    /// With the place of the file, behind any link, and its attributes.
    ReplaceFile(String, Box<FileAttributes>),
}

/// What a folder of the host holds. Nothing when it is yet to be created.
type Listing = Option<HashMap<String, FileAttributes>>;

/// Looks at what sending `sources` to `folder` would do. Changes nothing.
pub(crate) async fn plan(session: &SftpSession, sources: &[PathBuf], folder: &str) -> Result<Plan> {
    let mut plan = Plan::default();
    let mut names = HashSet::new();
    let mut waiting = Vec::new();
    let listing = list(session, folder).await?;
    for source in sources {
        let name = source.file_name().and_then(|name| name.to_str());
        let name = name.ok_or_else(|| unusable(source, &"its name cannot be used"))?;
        if !names.insert(name) {
            return Err(Error::File(format!("Two of them are named “{name}”")));
        }
        let metadata = fs::metadata(source).map_err(|error| unusable(source, &error))?;
        if !metadata.is_dir() && !metadata.is_file() {
            return Err(unusable(source, &"it is not a file"));
        }
        let to = files::join(folder, name);
        let place = plan
            .add(session, source, to, &metadata, &listing, false)
            .await?;
        waiting.extend(place);
    }
    while let Some((source, folder, listing)) = waiting.pop() {
        let Ok(entries) = fs::read_dir(&source) else {
            plan.skipped += 1;
            continue;
        };
        let mut entries: Vec<_> = entries.filter_map(std::result::Result::ok).collect();
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name();
            let link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
            let (Some(name), Ok(metadata)) = (name.to_str(), fs::metadata(&path)) else {
                plan.skipped += 1;
                continue;
            };
            // A link to a folder may lead back here.
            if !metadata.is_file() && (link || !metadata.is_dir()) {
                plan.skipped += 1;
                continue;
            }
            let to = files::join(&folder, name);
            let place = plan
                .add(session, &path, to, &metadata, &listing, true)
                .await?;
            waiting.extend(place);
        }
    }
    Ok(plan)
}

impl Plan {
    /// Adds a file, or a folder, which is returned to look into it.
    async fn add(
        &mut self,
        session: &SftpSession,
        from: &Path,
        to: String,
        metadata: &fs::Metadata,
        siblings: &Listing,
        nested: bool,
    ) -> Result<Option<(PathBuf, String, Listing)>> {
        let existing = siblings
            .as_ref()
            .and_then(|found| found.get(files::name(&to)));
        let existing = match existing {
            Some(link) if link.is_symlink() => {
                let target = session.metadata(to.as_str()).await;
                Some(target.map_err(|error| unreadable(&error, &to))?)
            }
            existing => existing.cloned(),
        };
        let found = existing.as_ref().map(files::kind);
        let mut item = |kind| {
            self.items.push(Item {
                from: from.to_owned(),
                to: to.clone(),
                kind,
                nested,
            });
        };
        if metadata.is_dir() {
            let listing = match found {
                None => {
                    item(Action::CreateFolder);
                    None
                }
                Some(Kind::Folder) => list(session, &to).await?,
                Some(_) => return Err(Error::File(format!("“{to}” is there, and not a folder"))),
            };
            return Ok(Some((from.to_owned(), to, listing)));
        }
        match (found, existing) {
            (Some(Kind::File), Some(attributes)) => {
                let place = session.canonicalize(to.as_str()).await;
                let place = place.map_err(|error| unreadable(&error, &to))?;
                item(Action::ReplaceFile(place.to_string(), Box::new(attributes)));
                self.replaced.push(to);
            }
            (Some(_), _) => return Err(Error::File(format!("“{to}” is there, and not a file"))),
            (None, _) => item(Action::CreateFile),
        }
        self.files += 1;
        self.bytes += metadata.len();
        Ok(None)
    }

    /// Does it, replacing only what the user agreed to.
    pub async fn run(
        self,
        session: &SftpSession,
        approved: &[String],
        progress: &Progress,
        unfinished: &Unfinished,
    ) -> Result<()> {
        if let Some(path) = self.replaced.iter().find(|path| !approved.contains(path)) {
            return Err(appeared(path));
        }
        for Item {
            from,
            to,
            kind,
            nested,
        } in self.items
        {
            if matches!(kind, Action::CreateFolder) {
                let created = session.create_dir(to.as_str()).await;
                created.map_err(|error| unwritable(&error, &to))?;
                continue;
            }
            match tokio::fs::File::open(&from).await {
                Ok(local) => send(session, local, &from, &to, kind, progress, unfinished).await?,
                Err(_) if nested => progress.skip(),
                Err(error) => return Err(unusable(&from, &error)),
            }
        }
        Ok(())
    }
}

/// The file being written on the host, to delete if it is not completed.
#[derive(Default)]
pub(crate) struct Unfinished(Mutex<Option<String>>);

impl Unfinished {
    pub async fn delete(&self, session: &SftpSession) {
        let Some(path) = lock(&self.0).take() else {
            return;
        };
        let removed = timeout(CLEANUP_TIMEOUT, session.remove_file(path.as_str())).await;
        if !matches!(removed, Ok(Ok(()))) {
            tracing::warn!("{path} could not be removed");
        }
    }
}

async fn send(
    session: &SftpSession,
    mut local: tokio::fs::File,
    from: &Path,
    to: &str,
    action: Action,
    progress: &Progress,
    unfinished: &Unfinished,
) -> Result<()> {
    let (place, former) = match action {
        Action::ReplaceFile(place, attributes) => (place, Some(attributes)),
        _ => (to.to_owned(), None),
    };
    let temporary = files::join(files::parent(&place), &temporary_name());
    let attributes = FileAttributes {
        permissions: former.is_some().then_some(PRIVATE),
        ..FileAttributes::empty()
    };
    let flags = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
    *lock(&unfinished.0) = Some(temporary.clone());
    let opened = session.open_with_flags_and_attributes(temporary.as_str(), flags, attributes);
    let mut remote = opened.await.map_err(|error| unwritable(&error, to))?;
    if let Some(former) = &former {
        keep_owner(&remote, former, to).await?;
    }

    let refused = |error: std::io::Error| {
        Error::File(format!(
            "“{to}” could not be written: {error}. The disk may be full."
        ))
    };
    let mut buffer = vec![0; BUFFER_BYTES];
    loop {
        let read = local.read(&mut buffer).await;
        let read = read.map_err(|error| unusable(from, &error))?;
        if read == 0 {
            break;
        }
        remote.write_all(&buffer[..read]).await.map_err(refused)?;
        progress.advance(read);
    }
    remote.flush().await.map_err(refused)?;
    if let Some(mode) = former.as_ref().and_then(|former| former.permissions) {
        let attributes = FileAttributes {
            permissions: Some(mode & PERMISSIONS),
            ..FileAttributes::empty()
        };
        let kept = remote.set_metadata(attributes).await;
        kept.map_err(|error| unwritable(&error, to))?;
    }
    remote.close().await.map_err(refused)?;

    if former.is_some() {
        replace(session, &temporary, &place)
            .await
            .map_err(|error| unwritable(&error, to))?;
    } else if let Err(error) = session.rename(temporary.as_str(), place.as_str()).await {
        // Unlike the other way to rename, this one never replaces.
        let there = session.symlink_metadata(place.as_str()).await.is_ok();
        return Err(if there {
            appeared(to)
        } else {
            unwritable(&error, to)
        });
    }
    lock(&unfinished.0).take();
    Ok(())
}

/// Gives a new file the owner of the one it replaces. A configuration file
/// that silently changes hands can stop a service.
async fn keep_owner(remote: &File, former: &FileAttributes, path: &str) -> Result<()> {
    let ours = remote.metadata().await;
    let ours = ours.map_err(|error| unreadable(&error, path))?;
    if (ours.uid, ours.gid) == (former.uid, former.gid) {
        return Ok(());
    }
    let owner = FileAttributes {
        uid: former.uid,
        gid: former.gid,
        ..FileAttributes::empty()
    };
    remote.set_metadata(owner).await.map_err(|_| {
        Error::File(format!(
            "“{path}” belongs to another user or group, which replacing it would change. Send it \
             elsewhere, then copy it there with sudo."
        ))
    })
}

async fn replace(
    session: &SftpSession,
    from: &str,
    to: &str,
) -> std::result::Result<(), SftpError> {
    if session.posix_rename(from, to).await? {
        return Ok(());
    }
    // Servers other than OpenSSH may not do it in one step.
    session.remove_file(to).await?;
    session.rename(from, to).await
}

async fn list(session: &SftpSession, folder: &str) -> Result<Listing> {
    let entries = session.read_dir(folder).await;
    let entries = entries.map_err(|error| unreadable(&error, folder))?;
    let named = entries.map(|entry| (entry.file_name().to_string(), entry.metadata()));
    Ok(Some(named.collect()))
}

/// Short, as the longest names leave no room for more.
fn temporary_name() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.unwrap_or_default().as_millis();
    format!(".ops-manager-{now}-{count}.part")
}

fn appeared(path: &str) -> Error {
    Error::File(format!(
        "“{path}” is there now. Send it again if you want to replace it."
    ))
}

fn unusable(path: &Path, reason: &dyn std::fmt::Display) -> Error {
    Error::File(format!("“{}” cannot be sent: {reason}", path.display()))
}

fn unwritable(error: &SftpError, path: &str) -> Error {
    Error::File(match error {
        SftpError::Status(status) if status.status_code == StatusCode::PermissionDenied => {
            format!("Your account cannot write in “{}”", files::parent(path))
        }
        SftpError::Status(status) => {
            format!("“{path}” could not be written: {}", status.error_message)
        }
        error => format!("“{path}” could not be written: {error}"),
    })
}
