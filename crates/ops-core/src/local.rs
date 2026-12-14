//! Shells of this computer, without SSH.

use std::{
    env,
    io::{self, ErrorKind, Read, Write},
    path::PathBuf,
    sync::mpsc as blocking,
    thread,
    time::Duration,
};

use portable_pty::{Child, ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use tokio::{
    sync::{mpsc, oneshot},
    task::spawn_blocking,
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::{
    Error, Result,
    script::Syntax,
    shell::{Exit, Input, Progress, Screen, Shell, Size, Source},
};

const READ_BYTES: usize = 16 * 1024;
/// Chunks read ahead of the interface. Past that the program has to wait.
const CHUNKS: usize = 16;
/// Time programs have to end once their terminal is gone.
const GRACE: Duration = Duration::from_secs(6);

/// What the interface needs to know about the shell of this computer.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Computer {
    pub shell: String,
    /// Windows redraws the screen in its own way, which depends on its version.
    pub windows_build: Option<u32>,
}

impl Computer {
    pub fn current() -> Self {
        Self {
            shell: shell_name(),
            windows_build: windows_build(),
        }
    }
}

/// How the shell of this computer reads a script.
pub const SYNTAX: Syntax = if cfg!(windows) {
    Syntax::PowerShell
} else {
    Syntax::Posix
};

#[cfg(windows)]
fn windows_build() -> Option<u32> {
    Some(windows_version::OsVersion::current().build)
}

#[cfg(not(windows))]
fn windows_build() -> Option<u32> {
    None
}

/// PowerShell 7 when it is installed.
#[cfg(windows)]
fn recent_powershell() -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("pwsh.exe"))
        // The Microsoft Store installs a link that cannot be followed.
        .find(|path| path.symlink_metadata().is_ok())
}

#[cfg(windows)]
fn shell_name() -> String {
    match recent_powershell() {
        Some(_) => "PowerShell".to_owned(),
        None => "Windows PowerShell".to_owned(),
    }
}

#[cfg(windows)]
fn command() -> CommandBuilder {
    let shell = recent_powershell().unwrap_or_else(|| {
        let system = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
    });
    let mut command = CommandBuilder::new(shell);
    command.arg("-NoLogo");
    command
}

#[cfg(not(windows))]
fn shell_name() -> String {
    let shell = PathBuf::from(CommandBuilder::new_default_prog().get_shell());
    shell
        .file_name()
        .map_or_else(|| "Shell".into(), |name| name.to_string_lossy().into())
}

/// The login shell: applications started from a desktop lack its environment.
#[cfg(not(windows))]
fn command() -> CommandBuilder {
    let mut command = CommandBuilder::new_default_prog();
    command.env("TERM", crate::shell::TERM);
    command.env("COLORTERM", "truecolor");
    command
}

struct Terminal {
    master: Box<dyn MasterPty + Send>,
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
}

impl Terminal {
    fn open(size: Size) -> Result<Self> {
        let failure = |error: &dyn ToString| Error::LocalShell(error.to_string());
        let pair = native_pty_system()
            .openpty(pty_size(size))
            .map_err(|error| failure(&error))?;
        let mut command = command();
        if let Some(home) = env::home_dir() {
            command.cwd(home);
        }
        // Both ends are bound first: nothing can fail once the shell runs.
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| failure(&error))?;
        let writer = pair.master.take_writer().map_err(|error| failure(&error))?;
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| failure(&error))?;
        Ok(Self {
            master: pair.master,
            reader,
            writer,
            child,
        })
    }
}

pub(crate) async fn start(size: Size, screen: impl Screen) -> Result<Shell> {
    let terminal = spawn_blocking(move || Terminal::open(size))
        .await
        .map_err(io::Error::other)??;
    let Terminal {
        master,
        reader,
        writer,
        mut child,
    } = terminal;
    let killer = child.clone_killer();
    let ended = CancellationToken::new();
    let (chunks, output) = mpsc::channel(CHUNKS);
    let (keys, typed) = blocking::channel();
    let (report, status) = oneshot::channel();

    // Terminals only offer blocking calls.
    thread::spawn(move || read_output(reader, &chunks));
    thread::spawn(move || write_input(writer, &typed));
    thread::spawn({
        let ended = ended.clone();
        move || {
            let exit = match child.wait() {
                Ok(status) => Exit::Finished {
                    code: Some(status.exit_code()),
                },
                Err(_) => Exit::Lost,
            };
            let _ = report.send(exit);
            ended.cancel();
        }
    });

    let source = Output {
        chunks: output,
        status: Some(status),
    };
    let (shell, input, closed) = Shell::attach(source, screen);
    tokio::spawn(async move {
        let master = control(master, input, keys, &closed, &ended).await;
        hang_up(master, killer, &ended).await;
    });
    Ok(shell)
}

/// Goes on reading once nobody listens: Windows waits for its output to be read
/// before it closes a terminal.
fn read_output(mut reader: impl Read, chunks: &mpsc::Sender<Vec<u8>>) {
    let mut buffer = vec![0; READ_BYTES];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return,
            Ok(length) => {
                let _ = chunks.blocking_send(buffer[..length].to_vec());
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            // How Unix reports that the program is gone.
            Err(_) => return,
        }
    }
}

fn write_input(mut writer: impl Write, typed: &blocking::Receiver<Vec<u8>>) {
    while let Ok(bytes) = typed.recv() {
        if writer
            .write_all(&bytes)
            .and_then(|()| writer.flush())
            .is_err()
        {
            return;
        }
    }
}

/// Forwards what the user does until the shell ends or is closed, then gives
/// the terminal back.
async fn control(
    master: Box<dyn MasterPty + Send>,
    mut input: mpsc::UnboundedReceiver<Input>,
    keys: blocking::Sender<Vec<u8>>,
    closed: &CancellationToken,
    ended: &CancellationToken,
) -> Box<dyn MasterPty + Send> {
    loop {
        let next = tokio::select! {
            next = input.recv() => next,
            () = closed.cancelled() => return master,
            () = ended.cancelled() => return master,
        };
        match next {
            Some(Input::Bytes(bytes)) => {
                let _ = keys.send(bytes);
            }
            Some(Input::Resize(size)) => {
                let _ = master.resize(pty_size(size));
            }
            None => return master,
        }
    }
}

/// Closes the terminal, which ends what runs in it, as closing the window of
/// any other terminal does.
async fn hang_up(
    master: Box<dyn MasterPty + Send>,
    mut killer: Box<dyn ChildKiller + Send + Sync>,
    ended: &CancellationToken,
) {
    // May wait for programs to end.
    let closing = spawn_blocking(move || drop(master));
    // On Unix the terminal lives until our reader is done: tell the shell.
    if cfg!(unix) && !ended.is_cancelled() {
        let _ = killer.kill();
    }
    if timeout(GRACE, ended.cancelled()).await.is_err() {
        let _ = killer.kill();
    }
    let _ = closing.await;
}

struct Output {
    chunks: mpsc::Receiver<Vec<u8>>,
    /// Taken once the output is over.
    status: Option<oneshot::Receiver<Exit>>,
}

impl Source for Output {
    async fn read(&mut self, batch: &mut Vec<u8>) -> Progress {
        if let Some(chunk) = self.chunks.recv().await {
            batch.extend(chunk);
            return Progress::More;
        }
        let Some(status) = &mut self.status else {
            return Progress::Over;
        };
        let exit = status.await.unwrap_or(Exit::Lost);
        self.status = None;
        Progress::Exited(exit)
    }
}

fn pty_size(size: Size) -> PtySize {
    let clamp = |length: u32| u16::try_from(length.max(1)).unwrap_or(u16::MAX);
    PtySize {
        rows: clamp(size.rows),
        cols: clamp(size.cols),
        pixel_width: 0,
        pixel_height: 0,
    }
}
