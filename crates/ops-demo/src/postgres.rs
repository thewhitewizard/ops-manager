//! A throwaway Postgres server, made with the programs of a local installation.
//!
//! It listens on the loopback interface only, on a free port, and keeps its
//! data in a folder of its own. Nothing is started when Postgres is not
//! installed: tests that need it are then skipped.

use std::{
    env, fs, io,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Points at the folder holding `pg_ctl`, when it is not found otherwise.
pub const BINARIES_VARIABLE: &str = "OPS_DEMO_POSTGRES_BIN";
/// The administrator of every cluster made here.
pub const SUPERUSER: &str = "postgres";

/// A running server, stopped when dropped.
pub struct Cluster {
    pub port: u16,
    pub password: String,
    binaries: PathBuf,
    data: PathBuf,
}

impl Cluster {
    /// Creates a cluster in `folder`, which is emptied first, and starts it.
    /// Returns `None` when Postgres is not installed.
    pub fn start(folder: &Path, password: &str) -> io::Result<Option<Self>> {
        let Some(binaries) = binaries() else {
            return Ok(None);
        };
        let data = folder.join("data");
        if data.exists() {
            // Left running by a demo that was killed.
            let _ = quiet(
                Command::new(binaries.join("pg_ctl"))
                    .args(["stop", "-m", "immediate", "-D"])
                    .arg(&data),
            );
            fs::remove_dir_all(&data)?;
        }
        fs::create_dir_all(folder)?;
        let password_file = folder.join("password");
        fs::write(&password_file, password)?;
        let created = quiet(
            Command::new(binaries.join("initdb"))
                .arg("-D")
                .arg(&data)
                .args(["-U", SUPERUSER, "--auth=scram-sha-256", "-E", "UTF8"])
                .args(["--locale=C", "--no-instructions"])
                .arg(format!("--pwfile={}", password_file.display())),
        );
        let _ = fs::remove_file(&password_file);
        created?;
        let port = free_port()?;
        quiet(
            Command::new(binaries.join("pg_ctl"))
                .args(["start", "-w", "-D"])
                .arg(&data)
                .arg("-l")
                .arg(folder.join("server.log"))
                .arg("-o")
                .arg(format!("-p {port} -c listen_addresses=127.0.0.1")),
        )?;
        Ok(Some(Self {
            port,
            password: password.to_owned(),
            binaries,
            data,
        }))
    }

    /// Runs SQL as the administrator, in `database`.
    pub fn run(&self, database: &str, sql: &str) -> io::Result<()> {
        let output = Command::new(self.binaries.join("psql"))
            .args(["-h", "127.0.0.1", "-p", &self.port.to_string()])
            .args(["-U", SUPERUSER, "-d", database])
            .args(["-v", "ON_ERROR_STOP=1", "-q", "-c", sql])
            .env("PGPASSWORD", &self.password)
            .stdin(Stdio::null())
            .output()?;
        if output.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(
                String::from_utf8_lossy(&output.stderr).into_owned(),
            ))
        }
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        let _ = quiet(
            Command::new(self.binaries.join("pg_ctl"))
                .args(["stop", "-m", "immediate", "-w", "-D"])
                .arg(&self.data),
        );
    }
}

/// Runs a program without its output: the server it starts would keep the
/// pipes open, and the wait would never end.
fn quiet(command: &mut Command) -> io::Result<()> {
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{command:?} failed: {status}")))
    }
}

fn free_port() -> io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// The folder holding `pg_ctl`: named by a variable, on the path, or where
/// the installers put it.
fn binaries() -> Option<PathBuf> {
    let program = format!("pg_ctl{}", env::consts::EXE_SUFFIX);
    if let Some(folder) = env::var_os(BINARIES_VARIABLE) {
        return Some(PathBuf::from(folder));
    }
    let on_path = env::var_os("PATH")
        .and_then(|path| env::split_paths(&path).find(|folder| folder.join(&program).is_file()));
    if on_path.is_some() {
        return on_path;
    }
    let roots = if cfg!(windows) {
        ["C:\\Program Files\\PostgreSQL", ""]
    } else {
        ["/usr/lib/postgresql", "/opt/homebrew/opt"]
    };
    let mut found: Vec<(u32, PathBuf)> = roots
        .iter()
        .filter_map(|root| fs::read_dir(root).ok())
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let version = name.trim_start_matches(|c: char| !c.is_ascii_digit());
            let version = version.split('.').next()?.parse().ok()?;
            let folder = entry.path().join("bin");
            folder.join(&program).is_file().then_some((version, folder))
        })
        .collect();
    found.sort();
    found.pop().map(|(_, folder)| folder)
}
