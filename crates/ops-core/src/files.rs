//! Folders and files of a host, read over SFTP. Only [`crate::transfer`] writes.

use std::{fmt::Display, io::SeekFrom, sync::Arc, time::Duration};

use futures_util::future::join_all;
use russh::ChannelMsg;
use russh_sftp::{
    client::{Config, SftpSession, error::Error as SftpError},
    protocol::{FileAttributes, StatusCode},
};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    sync::Mutex,
    time::timeout,
};

use crate::{Error, Result, connection::Connection};

/// More would be slow to show, and nobody reads it.
const MAX_ENTRIES: usize = 5000;
/// What is read of a file, at most.
const MAX_BYTES: u64 = 1024 * 1024;
/// Where to look for a zero, which text never has.
const PROBE_BYTES: usize = 8 * 1024;
const START_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    /// Absolute, without links.
    pub path: String,
    pub entries: Vec<Entry>,
    /// How many more there are.
    pub left_out: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    /// Whether it is a link; the rest then describes what it leads to.
    pub link: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Folder,
    File,
    /// A device, a socket, a link to nothing…
    Other,
}

/// Which part of a long file to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    Start,
    End,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Document {
    pub size: u64,
    /// In seconds since 1970.
    pub modified: Option<u32>,
    /// `None` when the file is not text.
    pub text: Option<String>,
    /// Whether `text` is only a part of the file.
    pub partial: bool,
}

/// The SFTP session of a connection, started when first needed.
#[derive(Default)]
pub(crate) struct Files(Mutex<Option<Arc<SftpSession>>>);

impl Files {
    /// Lists a folder, or the home directory when `path` is empty.
    pub async fn folder(&self, connection: &Connection, path: &str) -> Result<Folder> {
        let session = self.session(connection).await?;
        let listed = list(&session, if path.is_empty() { "." } else { path }).await;
        self.settle(listed, path).await
    }

    pub async fn read(&self, connection: &Connection, path: &str, part: Part) -> Result<Document> {
        let session = self.session(connection).await?;
        let attributes = session.metadata(path).await;
        let attributes = self.settle(attributes, path).await?;
        // Opening a pipe would wait for someone to write to it.
        if !attributes.is_regular() {
            return Err(Error::File(format!("“{path}” is not a file")));
        }
        let bytes = read(&session, path, &attributes, part).await;
        let bytes = self.settle(bytes, path).await?;
        // Some files of /proc and /sys claim to be empty.
        let size = attributes.len().max(bytes.len() as u64);
        let partial = bytes.len() as u64 > MAX_BYTES || size > bytes.len() as u64;
        Ok(Document {
            size,
            modified: attributes.mtime,
            text: decode(bytes, partial.then_some(part)),
            partial,
        })
    }

    /// Where a process of the host is, read through the session already open,
    /// if any: servers that allow few sessions at once (`MaxSessions`) may
    /// have no room left for a command. What runs in the foreground of its
    /// terminal counts first, as for [`crate::whereabouts::LIST`].
    pub async fn whereabouts(&self, process: u32) -> Option<String> {
        let session = self.0.lock().await.clone()?;
        let mut stat = Vec::new();
        let mut file = session.open(format!("/proc/{process}/stat")).await.ok()?;
        let read = (&mut file).take(4096).read_to_end(&mut stat).await;
        let _ = file.close().await;
        read.ok()?;
        let foreground = crate::whereabouts::foreground(&String::from_utf8_lossy(&stat));
        for process in foreground.into_iter().chain([process]) {
            if let Ok(folder) = session.read_link(format!("/proc/{process}/cwd")).await {
                let folder = folder.to_string();
                return Some(folder.trim_end_matches(" (deleted)").to_owned());
            }
        }
        None
    }

    async fn session(&self, connection: &Connection) -> Result<Arc<SftpSession>> {
        let mut session = self.0.lock().await;
        if let Some(session) = &*session {
            return Ok(session.clone());
        }
        let started = Arc::new(start(connection, Config::default()).await?);
        *session = Some(started.clone());
        Ok(started)
    }

    /// Words a failure, and drops the session unless it is still usable.
    async fn settle<T>(&self, result: std::result::Result<T, SftpError>, path: &str) -> Result<T> {
        let error = match result {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        Err(match error {
            SftpError::Status(status) => {
                Error::File(explain(status.status_code, &status.error_message, path))
            }
            SftpError::Timeout => {
                self.0.lock().await.take();
                Error::Timeout
            }
            other => {
                self.0.lock().await.take();
                Error::File(format!("The files could not be read: {other}"))
            }
        })
    }
}

pub(crate) async fn start(connection: &Connection, config: Config) -> Result<SftpSession> {
    let starting = timeout(START_TIMEOUT, open(connection, config)).await;
    starting.map_err(|_| Error::Timeout)?
}

async fn open(connection: &Connection, config: Config) -> Result<SftpSession> {
    let mut channel = connection.open_channel().await?;
    channel.request_subsystem(true, "sftp").await?;
    loop {
        match channel.wait().await {
            Some(ChannelMsg::Success) => break,
            Some(ChannelMsg::Failure) | None => {
                return Err(Error::File(
                    "This server does not give access to its files (Subsystem sftp in its \
                     sshd_config)"
                        .into(),
                ));
            }
            Some(_) => {}
        }
    }
    let session = SftpSession::new_with_config(channel.into_stream(), config).await;
    session.map_err(|error| Error::File(format!("The files could not be read: {error}")))
}

async fn list(session: &SftpSession, path: &str) -> std::result::Result<Folder, SftpError> {
    let path = session.canonicalize(path).await?.to_string();
    let mut found: Vec<_> = session
        .read_dir(path.as_str())
        .await?
        .map(|entry| (entry.file_name().to_string(), entry.metadata()))
        .collect();
    let left_out = found.len().saturating_sub(MAX_ENTRIES);
    found.truncate(MAX_ENTRIES);
    let path = &path;
    let mut entries = join_all(found.into_iter().map(async |(name, attributes)| {
        let link = attributes.is_symlink();
        let target = if link {
            let target = session.metadata(join(path, &name)).await;
            target.unwrap_or_default()
        } else {
            attributes
        };
        Entry {
            kind: kind(&target),
            link,
            size: target.len(),
            name,
        }
    }))
    .await;
    entries.sort_by_cached_key(|entry| {
        let rank = u8::from(entry.kind != Kind::Folder);
        (rank, entry.name.to_lowercase(), entry.name.clone())
    });
    Ok(Folder {
        path: path.clone(),
        entries,
        left_out,
    })
}

async fn read(
    session: &SftpSession,
    path: &str,
    attributes: &FileAttributes,
    part: Part,
) -> std::result::Result<Vec<u8>, SftpError> {
    let mut file = session.open(path).await?;
    if part == Part::End {
        let start = attributes.len().saturating_sub(MAX_BYTES);
        file.seek(SeekFrom::Start(start)).await?;
    }
    let mut bytes = Vec::new();
    // One more, to know whether there is more.
    let read = (&mut file)
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .await;
    let _ = file.close().await;
    read?;
    Ok(bytes)
}

pub(crate) fn join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

/// The last part of a path.
pub(crate) fn name(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    path.rsplit('/').next().unwrap_or(path)
}

pub(crate) fn parent(path: &str) -> &str {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some((parent, _)) if !parent.is_empty() => parent,
        _ => "/",
    }
}

pub(crate) fn kind(attributes: &FileAttributes) -> Kind {
    if attributes.is_dir() {
        Kind::Folder
    } else if attributes.is_regular() {
        Kind::File
    } else {
        Kind::Other
    }
}

/// Text of a file, without the line that `part` cuts.
fn decode(mut bytes: Vec<u8>, part: Option<Part>) -> Option<String> {
    if bytes.iter().take(PROBE_BYTES).any(|byte| *byte == 0) {
        return None;
    }
    let newline = |byte: &u8| *byte == b'\n';
    match part {
        Some(Part::Start) => {
            if let Some(end) = bytes.iter().rposition(newline) {
                bytes.truncate(end + 1);
            }
        }
        Some(Part::End) => {
            if let Some(end) = bytes.iter().position(newline) {
                bytes.drain(..=end);
            }
        }
        None => {}
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn explain(code: StatusCode, message: &dyn Display, path: &str) -> String {
    let path = if path.is_empty() { "~" } else { path };
    match code {
        StatusCode::PermissionDenied => format!("Your account cannot read “{path}”"),
        StatusCode::NoSuchFile => format!("“{path}” does not exist"),
        _ => format!("“{path}” could not be read: {message}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_whole_lines() {
        let text = |bytes: &[u8], part| decode(bytes.to_vec(), part);
        assert_eq!(text(b"a\nb", None).unwrap(), "a\nb");
        assert_eq!(text(b"a\nb\xc3", Some(Part::Start)).unwrap(), "a\n");
        assert_eq!(text(b"\xa9a\nb", Some(Part::End)).unwrap(), "b");
        assert_eq!(text(b"one line", Some(Part::End)).unwrap(), "one line");
        assert_eq!(text(b"\x7fELF\0", None), None);
        assert_eq!(text(b"", None).unwrap(), "");
    }
}
