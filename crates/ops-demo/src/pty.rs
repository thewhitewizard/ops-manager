//! Bridges an SSH channel to a local shell.

use std::{
    error::Error,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::OnceLock,
};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use russh::{Channel, ChannelMsg, server::Msg};
use tokio::sync::mpsc;

use crate::files;

pub async fn run(
    channel: Channel<Msg>,
    name: String,
    folder: &Path,
    (cols, rows): (u32, u32),
    mut resizes: mpsc::UnboundedReceiver<(u32, u32)>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let pair = native_pty_system().openpty(size(cols, rows))?;
    let mut child = pair.slave.spawn_command(shell(&name, folder))?;
    drop(pair.slave);
    let mut killer = child.clone_killer();
    let mut output = pair.master.try_clone_reader()?;
    let mut input = pair.master.take_writer()?;
    let (mut reader, writer) = channel.split();

    let (printed, mut to_send) = mpsc::channel::<Vec<u8>>(16);
    std::thread::spawn(move || {
        let mut buffer = [0; 16 * 1024];
        while let Ok(count @ 1..) = output.read(&mut buffer) {
            if printed.blocking_send(buffer[..count].to_vec()).is_err() {
                break;
            }
        }
    });
    let (exited, mut exit) = mpsc::channel(1);
    std::thread::spawn(move || {
        let code = child.wait().map_or(1, |status| status.exit_code());
        let _ = exited.blocking_send(code);
    });

    let code = loop {
        tokio::select! {
            Some(bytes) = to_send.recv() => writer.data_bytes(bytes).await?,
            Some((cols, rows)) = resizes.recv() => pair.master.resize(size(cols, rows))?,
            Some(code) = exit.recv() => break code,
            message = reader.wait() => match message {
                Some(ChannelMsg::Data { data }) => {
                    input.write_all(&data)?;
                    input.flush()?;
                }
                Some(ChannelMsg::Close) | None => {
                    let _ = killer.kill();
                    return Ok(());
                }
                Some(_) => {}
            },
        }
    };
    writer.exit_status(code).await?;
    writer.close().await?;
    Ok(())
}

fn size(cols: u32, rows: u32) -> PtySize {
    PtySize {
        cols: cols.try_into().unwrap_or(80),
        rows: rows.try_into().unwrap_or(24),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Runs one command without a terminal.
pub async fn exec(
    channel: Channel<Msg>,
    command: &str,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut process = tokio::process::Command::new(shell_program());
    if process.as_std().get_program() != "powershell.exe" {
        // A login shell, for the usual programs to be found.
        process.arg("-l");
    }
    let output = process
        .args(["-c", command])
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    channel.data_bytes(output.stdout).await?;
    channel.extended_data_bytes(1, output.stderr).await?;
    let code = output.status.code().unwrap_or(1).cast_unsigned();
    channel.exit_status(code).await?;
    channel.close().await?;
    Ok(())
}

fn shell_program() -> &'static str {
    const GIT_BASH: &str = r"C:\Program Files\Git\bin\bash.exe";
    if cfg!(windows) && Path::new(GIT_BASH).exists() {
        GIT_BASH
    } else if cfg!(windows) {
        "powershell.exe"
    } else {
        "bash"
    }
}

/// Makes a shell of this computer look like one of the host, whose project is
/// elsewhere, and say where it is.
const START: &str = r#"
root=$PWD
project=/srv/bookshop
cd() {
  case "$1" in
    "$project"*) builtin cd "$root${1#"$project"}" ;;
    *) builtin cd "$@" ;;
  esac
}
arrive() {
  folder=${PWD/#"$root"/$project}
  printf %s "$folder" > "$OPS_DEMO_FOLDER"
}
PROMPT_COMMAND=arrive
PS1='\[\e[32m\]deploy@$OPS_DEMO_HOST\[\e[0m\]:\[\e[34m\]$folder\[\e[0m\]\$ '
"#;

fn start_file() -> PathBuf {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    let create = || {
        let file = std::env::temp_dir().join("ops-demo.bashrc");
        if let Err(error) = std::fs::write(&file, START) {
            eprintln!("demo shell: {error}");
        }
        file
    };
    FILE.get_or_init(create).clone()
}

/// The shell writes where it is in the file `folder`.
fn shell(name: &str, folder: &Path) -> CommandBuilder {
    let program = shell_program();
    let mut command = CommandBuilder::new(program);
    if program.contains("bash") {
        command.arg("--rcfile");
        command.arg(start_file());
        command.arg("-i");
    }
    command.env("TERM", "xterm-256color");
    command.env("OPS_DEMO_HOST", name);
    command.env("OPS_DEMO_FOLDER", folder);
    command.cwd(files::project());
    command
}
