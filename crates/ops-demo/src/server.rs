use std::{
    collections::{BTreeMap, HashMap},
    fs,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use russh::{
    Channel, ChannelId, ChannelMsg, ChannelOpenFailure, ChannelWriteHalf, MethodKind, MethodSet,
    Pty,
    server::{self, Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::mpsc,
};

use crate::{
    Login, Options, ShellMode, disk,
    docker::{self, Docker, Reply},
    files::{self, Files},
    pty,
    sessions::Sessions,
    tmux::Tmux,
    usage,
};

const PROGRAM_TIME: Duration = Duration::from_millis(150);
const FLOOD_CHUNKS: usize = 256;
const FLOOD_CHUNK: usize = 32 * 1024;

pub struct Server {
    options: Options,
    docker: Arc<Mutex<Docker>>,
    tmux: Arc<Mutex<Tmux>>,
    sessions: Arc<Mutex<Sessions>>,
}

impl Server {
    pub fn new(options: Options) -> Self {
        Self {
            options,
            docker: Arc::default(),
            tmux: Arc::default(),
            sessions: Arc::default(),
        }
    }
}

impl server::Server for Server {
    type Handler = Client;

    fn new_client(&mut self, _: Option<SocketAddr>) -> Client {
        Client {
            options: self.options.clone(),
            docker: self.docker.clone(),
            tmux: self.tmux.clone(),
            sessions: self.sessions.clone(),
            channels: HashMap::new(),
            rooms: HashMap::new(),
            room: Room::default(),
            terminals: HashMap::new(),
            folders: Arc::default(),
            opened: 0,
        }
    }
}

/// Where a terminal is: known, or written by its shell in a file.
enum Place {
    At(String),
    In(PathBuf),
}

/// The terminals of a connection, by age.
type Folders = Arc<Mutex<BTreeMap<u32, Place>>>;

/// Removes a terminal from the list once it is over.
struct Presence(Folders, u32);

impl Presence {
    fn go(&self, place: Place) {
        let mut folders = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        folders.insert(self.1, place);
    }
}

impl Drop for Presence {
    fn drop(&mut self) {
        let mut folders = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Place::In(file)) = folders.remove(&self.1) {
            let _ = fs::remove_file(file);
        }
    }
}

/// Counts the sessions of a connection: one copy for each.
type Room = Arc<()>;

#[derive(Default)]
struct Terminal {
    size: (u32, u32),
    resized: Option<mpsc::UnboundedSender<(u32, u32)>>,
}

pub struct Client {
    options: Options,
    docker: Arc<Mutex<Docker>>,
    tmux: Arc<Mutex<Tmux>>,
    sessions: Arc<Mutex<Sessions>>,
    channels: HashMap<ChannelId, Channel<Msg>>,
    /// Held for each of them, then by what runs there until it ends.
    rooms: HashMap<ChannelId, Room>,
    room: Room,
    terminals: HashMap<ChannelId, Terminal>,
    folders: Folders,
    opened: u32,
}

impl Client {
    /// Answers that differ between hosts, to compare them.
    fn describe(&self, command: &str) -> Option<Reply> {
        let name = self.options.name.as_str();
        let text = match (command.trim(), name) {
            ("hostname", _) => format!("{name}\n"),
            ("docker --version", "pi-garage") => {
                return Some(Reply::Error {
                    text: "bash: line 1: docker: command not found\n",
                    status: 127,
                });
            }
            ("docker --version", "bookshop-staging") => {
                "Docker version 27.3.1, build ce12230\n".into()
            }
            ("docker --version", _) => "Docker version 28.5.1, build e180ab8\n".into(),
            _ => return None,
        };
        Some(Reply::Text { text, status: 0 })
    }

    fn ask_docker(&self, command: &str) -> Option<Reply> {
        let mut docker = self.docker.lock().unwrap_or_else(PoisonError::into_inner);
        docker.answer(command, self.options.docker_needs_sudo)
    }

    fn freed(&self) -> u64 {
        let docker = self.docker.lock().unwrap_or_else(PoisonError::into_inner);
        docker.freed()
    }

    fn ask_tmux(&self, command: &str) -> Option<Reply> {
        let mut tmux = self.tmux.lock().unwrap_or_else(PoisonError::into_inner);
        let answer = tmux.answer(command)?;
        Some(if self.options.tmux {
            answer
        } else {
            Reply::Error {
                text: "bash: line 1: tmux: command not found\n",
                status: 127,
            }
        })
    }

    fn ask_sessions(&self, command: &str) -> Option<Reply> {
        let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        sessions.answer(command)
    }

    /// Answers like a Linux host asked for the folders of its terminals.
    fn tell_folders(&self, command: &str) -> Option<Reply> {
        if !command.contains("/proc/[0-9]*") {
            return None;
        }
        let folders = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        let lines = folders.iter().map(|(id, place)| {
            let folder = match place {
                Place::At(folder) => folder.clone(),
                Place::In(file) => fs::read_to_string(file).unwrap_or_default(),
            };
            format!("{id} {} {folder}\n", 1000 + id)
        });
        Some(Reply::Text {
            text: lines.collect(),
            status: 0,
        })
    }

    fn appear(&mut self) -> Presence {
        self.opened += 1;
        let presence = Presence(self.folders.clone(), self.opened);
        presence.go(Place::At(files::PROJECT.into()));
        presence
    }

    fn start_shell(&mut self, id: ChannelId, session: &mut Session) {
        let Some(channel) = self.channels.remove(&id) else {
            return;
        };
        let room = self.rooms.remove(&id);
        let presence = self.appear();
        let (resized, resizes) = mpsc::unbounded_channel();
        let terminal = self.terminals.entry(id).or_default();
        terminal.resized = Some(resized);
        let size = terminal.size;
        match self.options.shell {
            ShellMode::Local => {
                let name = self.options.name.clone();
                static STARTED: AtomicU32 = AtomicU32::new(0);
                let count = STARTED.fetch_add(1, Ordering::Relaxed);
                let name_on_disk = format!("ops-demo-{}-{count}", std::process::id());
                let file = std::env::temp_dir().join(name_on_disk);
                presence.go(Place::In(file.clone()));
                tokio::spawn(async move {
                    let _held = (presence, room);
                    if let Err(error) = pty::run(channel, name, &file, size, resizes).await {
                        eprintln!("demo shell stopped: {error}");
                    }
                });
            }
            ShellMode::Scripted => {
                let shell = scripted(channel, session.handle(), size, resizes, presence);
                tokio::spawn(async move {
                    let _room = room;
                    shell.await;
                });
            }
        }
    }
}

impl server::Handler for Client {
    type Error = russh::Error;

    async fn auth_publickey(
        &mut self,
        _user: &str,
        offered: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(match &self.options.login {
            Login::Key(key) if key.key_data() == offered.public_key.key_data() => Auth::Accept,
            _ => Auth::reject(),
        })
    }

    async fn auth_password(&mut self, _user: &str, offered: &str) -> Result<Auth, Self::Error> {
        Ok(match &self.options.login {
            Login::Password(password) if password == offered => Auth::Accept,
            // Like OpenSSH, let the client try again.
            _ => Auth::Reject {
                proceed_with_methods: Some(MethodSet::from([MethodKind::Password].as_slice())),
                partial_success: false,
            },
        })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if Arc::strong_count(&self.room) > self.options.max_sessions {
            reply.reject(ChannelOpenFailure::ConnectFailed).await;
            return Ok(());
        }
        self.rooms.insert(channel.id(), self.room.clone());
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _originator: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if !self.options.forwarding {
            let reason = ChannelOpenFailure::AdministrativelyProhibited;
            reply.reject(reason).await;
            return Ok(());
        }
        let service = docker::service_at(host, port);
        let (host, port) = match (service, self.options.postgres) {
            // The real servers behind the database containers.
            (Some(name), Some(local)) if docker::is_database(name) => ("127.0.0.1", local),
            (Some(name), _) if docker::is_mongo(name) && self.options.mongo.is_some() => {
                ("127.0.0.1", self.options.mongo.unwrap_or_default())
            }
            (Some(name), _) => {
                reply.accept().await;
                tokio::spawn(greet(channel, name));
                return Ok(());
            }
            (None, _) => (host, port.try_into().unwrap_or(0)),
        };
        match tokio::net::TcpStream::connect((host, port)).await {
            Ok(mut target) => {
                reply.accept().await;
                tokio::spawn(async move {
                    let mut tunnel = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut tunnel, &mut target).await;
                });
            }
            Err(_) => reply.reject(ChannelOpenFailure::ConnectFailed).await,
        }
        Ok(())
    }

    async fn pty_request(
        &mut self,
        id: ChannelId,
        _term: &str,
        cols: u32,
        rows: u32,
        _width: u32,
        _height: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.terminals.entry(id).or_default().size = (cols, rows);
        session.channel_success(id)
    }

    async fn window_change_request(
        &mut self,
        id: ChannelId,
        cols: u32,
        rows: u32,
        _width: u32,
        _height: u32,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(resized) = self.terminals.get(&id).and_then(|t| t.resized.as_ref()) {
            let _ = resized.send((cols, rows));
        }
        Ok(())
    }

    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        self.start_shell(id, session);
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        // Like OpenSSH, the files take a session for as long as they are read.
        let room = self.rooms.remove(&id);
        match self.channels.remove(&id) {
            Some(channel) if name == "sftp" => {
                session.channel_success(id)?;
                tokio::spawn(async move {
                    let _room = room;
                    russh_sftp::server::run(channel.into_stream(), Files::default()).await;
                });
                Ok(())
            }
            _ => session.channel_failure(id),
        }
    }

    async fn exec_request(
        &mut self,
        id: ChannelId,
        command: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        let command = String::from_utf8_lossy(command).into_owned();
        let answer = self
            .describe(&command)
            .or_else(|| self.ask_docker(&command))
            .or_else(|| disk::answer(&command, self.freed()))
            .or_else(|| usage::answer(&command, &self.options.name))
            .or_else(|| self.ask_sessions(&command))
            .or_else(|| self.tell_folders(&command))
            .or_else(|| self.ask_tmux(&command));
        if answer.is_none()
            && matches!(self.options.shell, ShellMode::Local)
            && let Some(channel) = self.channels.remove(&id)
        {
            let room = self.rooms.remove(&id);
            tokio::spawn(async move {
                let _room = room;
                if let Err(error) = pty::exec(channel, &command).await {
                    eprintln!("demo command stopped: {error}");
                }
            });
            return Ok(());
        }
        let reply = answer
            .or_else(|| scripted_command(&command))
            .unwrap_or(Reply::Error {
                text: "command not found\n",
                status: 127,
            });
        if matches!(reply, Reply::Shell) {
            self.start_shell(id, session);
        } else if let Some(channel) = self.channels.remove(&id) {
            // Only terminals count, not commands.
            let presence = self.terminals.contains_key(&id).then(|| self.appear());
            let room = self.rooms.remove(&id);
            let local = matches!(self.options.shell, ShellMode::Local);
            tokio::spawn(async move {
                let _held = (presence, room);
                // Starting a program takes a moment on a real host.
                if local {
                    tokio::time::sleep(PROGRAM_TIME).await;
                }
                respond(channel, reply).await;
            });
        }
        Ok(())
    }
}

async fn respond(channel: Channel<Msg>, reply: Reply) {
    let (mut reader, writer) = channel.split();
    let status = match reply {
        Reply::Text { text, status } => {
            let _ = writer.data_bytes(text).await;
            status
        }
        Reply::Error { text, status } => {
            let _ = writer.extended_data_bytes(1, text).await;
            status
        }
        Reply::Logs(name) => {
            let closed = async { while reader.wait().await.is_some() {} };
            tokio::select! {
                () = closed => {}
                () = print_logs(&writer, &name) => {}
            }
            0
        }
        Reply::Shell => 0,
    };
    finish(&writer, status).await;
}

/// Answers one HTTP request with the name of the container.
/// Answers like the web page of a container, and its health page.
async fn greet(channel: Channel<Msg>, name: &str) {
    let mut stream = channel.into_stream();
    let mut request = [0; 4096];
    let Ok(read @ 1..) = stream.read(&mut request).await else {
        return;
    };
    let request = String::from_utf8_lossy(&request[..read]);
    let path = request.split(' ').nth(1).unwrap_or("/");
    let (status, kind, page) = match path.starts_with("/health") {
        true if docker::is_unhealthy(name) => (
            "503 Service Unavailable",
            "application/json",
            r#"{"status":"unhealthy","database":"timeout"}"#.to_owned(),
        ),
        true => (
            "200 OK",
            "application/json",
            r#"{"status":"ok"}"#.to_owned(),
        ),
        false => (
            "200 OK",
            "text/html",
            format!("<!doctype html><title>{name}</title><h1>{name}</h1>"),
        ),
    };
    let answer = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.write_all(answer.as_bytes()).await;
    let _ = stream.shutdown().await;
}

async fn print_logs(writer: &ChannelWriteHalf<Msg>, name: &str) {
    const REQUESTS: [&str; 4] = [
        "\x1b[32m200\x1b[0m GET /books?page=2 14ms",
        "\x1b[32m200\x1b[0m GET /health 1ms",
        "\x1b[33m404\x1b[0m GET /favicon.ico 2ms",
        "\x1b[32m201\x1b[0m POST /orders 38ms",
    ];
    const HISTORY: usize = 40;
    for (count, request) in REQUESTS.iter().cycle().enumerate() {
        let line = format!("{name} | request {:05} {request}\r\n", count + 1);
        if writer.data_bytes(line).await.is_err() {
            return;
        }
        if count > HISTORY {
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
    }
}

async fn scripted(
    channel: Channel<Msg>,
    session: server::Handle,
    mut size: (u32, u32),
    mut resizes: mpsc::UnboundedReceiver<(u32, u32)>,
    presence: Presence,
) {
    let (mut reader, writer) = channel.split();
    let mut line = Vec::new();
    loop {
        let data = tokio::select! {
            biased;
            Some(resized) = resizes.recv() => {
                size = resized;
                continue;
            }
            message = reader.wait() => match message {
                Some(ChannelMsg::Data { data }) => data,
                Some(_) => continue,
                None => return,
            },
        };
        let _ = writer.data_bytes(data.clone()).await;
        line.extend_from_slice(&data);
        if line.pop_if(|last| *last == b'\r').is_none() {
            continue;
        }
        match std::mem::take(&mut line).as_slice() {
            b"exit" => return finish(&writer, 0).await,
            [b'c', b'd', b' ', folder @ ..] => {
                presence.go(Place::At(String::from_utf8_lossy(folder).into_owned()));
            }
            b"size" => {
                let answer = format!("{}x{}\n", size.0, size.1);
                let _ = writer.data_bytes(answer).await;
            }
            b"flood" => {
                for _ in 0..FLOOD_CHUNKS {
                    let _ = writer.data_bytes(vec![b'x'; FLOOD_CHUNK]).await;
                }
                let _ = writer.data_bytes("done").await;
            }
            b"hang up" => {
                let reason = russh::Disconnect::ByApplication;
                let _ = session
                    .disconnect(reason, String::new(), String::new())
                    .await;
                return;
            }
            _ => {}
        }
    }
}

/// The few commands a scripted host knows, besides Docker's.
fn scripted_command(command: &str) -> Option<Reply> {
    let (name, rest) = command.split_once(' ')?;
    (name == "echo").then(|| Reply::Text {
        text: format!("{rest}\n"),
        status: 0,
    })
}

async fn finish(writer: &ChannelWriteHalf<Msg>, status: u32) {
    let _ = writer.exit_status(status).await;
    let _ = writer.eof().await;
    let _ = writer.close().await;
}
