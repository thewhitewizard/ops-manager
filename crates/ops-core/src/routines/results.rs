//! What routines printed, kept as one text file per run and host.

use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    path::PathBuf,
};

use jiff::ZonedDateTime;

/// Output past this size is dropped: a runaway command must not fill the disk.
const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;
/// Only the end of a large file is shown.
const MAX_SHOWN_BYTES: u64 = 512 * 1024;

#[derive(Debug, Clone)]
pub(super) struct Results {
    root: PathBuf,
}

impl Results {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn folder(&self, routine: &str) -> PathBuf {
        self.root.join(file_name(routine))
    }

    /// Starts a new file, never reusing an existing one.
    pub fn create(
        &self,
        routine: &str,
        host: &str,
        started: &ZonedDateTime,
    ) -> io::Result<Recording> {
        let folder = self.folder(routine);
        fs::create_dir_all(&folder)?;
        let stem = format!(
            "{} {}",
            started.strftime("%Y-%m-%d %H.%M.%S"),
            file_name(host)
        );
        let mut copy = 1;
        loop {
            let name = match copy {
                1 => format!("{stem}.txt"),
                _ => format!("{stem} ({copy}).txt"),
            };
            match File::create_new(folder.join(&name)) {
                Ok(file) => {
                    return Ok(Recording {
                        file,
                        path: format!("{}/{name}", file_name(routine)),
                        room: MAX_FILE_BYTES,
                        failure: None,
                    });
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => copy += 1,
                Err(error) => return Err(error),
            }
        }
    }

    /// The end of a file written earlier. `path` comes from the history.
    pub fn read(&self, path: &str) -> io::Result<String> {
        let mut file = File::open(self.root.join(path))?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(size.saturating_sub(MAX_SHOWN_BYTES)))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn delete(&self, path: &str) {
        let path = self.root.join(path);
        if let Err(error) = fs::remove_file(&path)
            && error.kind() != ErrorKind::NotFound
        {
            tracing::warn!("could not delete {}: {error}", path.display());
        }
    }
}

/// A file being written.
pub(super) struct Recording {
    file: File,
    /// Where the file is, from the root of the results.
    pub path: String,
    room: u64,
    /// First write error, after which nothing more is written.
    failure: Option<io::Error>,
}

impl Recording {
    pub fn write(&mut self, bytes: &[u8]) {
        if self.room == 0 || self.failure.is_some() {
            return;
        }
        let kept = bytes
            .len()
            .min(usize::try_from(self.room).unwrap_or(usize::MAX));
        self.room -= kept as u64;
        let mut result = self.file.write_all(&bytes[..kept]);
        if self.room == 0 {
            result = result.and_then(|()| self.file.write_all(b"\n[output too long, cut here]\n"));
        }
        self.failure = result.err();
    }

    pub fn finish(self) -> io::Result<()> {
        self.failure.map_or(Ok(()), Err)
    }
}

/// Makes a name acceptable for a file on every system.
fn file_name(name: &str) -> String {
    const RESERVED: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];
    let clean: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .take(80)
        .collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    let device = clean.split('.').next().unwrap_or_default().to_lowercase();
    let device = device.trim_end_matches(|c: char| c.is_ascii_digit());
    if clean.is_empty() || RESERVED.contains(&device) {
        format!("_{clean}")
    } else {
        clean.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_folder() {
        for (name, expected) in [
            ("Disk usage", "Disk usage"),
            ("../../etc", "..-..-etc"),
            ("..", "_"),
            ("a/b:c ", "a-b-c"),
            ("NUL", "_NUL"),
            ("com1.log", "_com1.log"),
            ("", "_"),
        ] {
            assert_eq!(file_name(name), expected);
        }
    }

    #[test]
    fn files_are_never_overwritten() {
        let directory = tempfile::tempdir().unwrap();
        let results = Results::new(directory.path().to_owned());
        let now: ZonedDateTime = "2026-12-13T08:00[Europe/Paris]".parse().unwrap();
        for text in ["one", "two"] {
            let mut file = results.create("Disk", "web", &now).unwrap();
            file.write(text.as_bytes());
            file.finish().unwrap();
        }
        assert_eq!(
            results.read("Disk/2026-12-13 08.00.00 web.txt").unwrap(),
            "one"
        );
        assert_eq!(
            results
                .read("Disk/2026-12-13 08.00.00 web (2).txt")
                .unwrap(),
            "two"
        );
    }
}
