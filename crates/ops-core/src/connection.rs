use std::{
    future::pending,
    io::{self, ErrorKind},
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant},
};

use russh::{
    Channel, ChannelMsg, ChannelOpenFailure, ChannelReadHalf, ChannelStream, ChannelWriteHalf,
    client::{self, Handle, Msg},
    keys::{HashAlg, PublicKeyOrCertificate},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    runtime,
    sync::Notify,
    time::timeout,
};

use crate::{
    Error, HostKeyQuestion, HostKeyStore, Prompter, Result, auth,
    host_keys::Verdict,
    ssh_config::{HostSettings, UnknownHostKey},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const EXEC_TIMEOUT: Duration = Duration::from_secs(20);
/// How long to wait for another session to end, and between two attempts.
const ROOM_TIMEOUT: Duration = Duration::from_secs(4);
const ROOM_DELAY: Duration = Duration::from_millis(150);
const MISSED_KEEPALIVES: usize = 3;

/// The channels of a connection are read in turn, whether or not their data is
/// consumed: one that stops being read ends up blocking the shells next to it.
/// So a tunnel holds this much for a program that reads slowly, and gives up
/// on one that reads nothing more for a while, such as a paused download.
const MAX_WAITING_BYTES: usize = 32 * 1024 * 1024;
const STALL_TIMEOUT: Duration = Duration::from_secs(3);

/// Which stream of a command printed something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stream {
    Out,
    Error,
}

/// Collected result of a command that ran without a terminal.
#[derive(Debug)]
pub(crate) struct Output {
    pub status: Option<u32>,
    pub stdout: String,
    pub stderr: String,
}

/// An authenticated SSH connection; shells and commands are channels on it.
/// Dropping it disconnects.
pub(crate) struct Connection {
    handle: Handle<ClientHandler>,
    /// The hop this connection is tunnelled through, kept open with it.
    _via: Option<Box<Connection>>,
}

impl Connection {
    /// Connects to the last host of `route`, tunnelling through the others.
    pub async fn open(
        route: Vec<HostSettings>,
        host_keys: &HostKeyStore,
        prompter: &Arc<dyn Prompter>,
    ) -> Result<Self> {
        let mut via: Option<Box<Connection>> = None;
        for settings in route {
            let next = Self::hop(&settings, via.take(), host_keys, prompter).await?;
            via = Some(Box::new(next));
        }
        via.map(|connection| *connection).ok_or(Error::Cancelled)
    }

    async fn hop(
        settings: &HostSettings,
        via: Option<Box<Connection>>,
        host_keys: &HostKeyStore,
        prompter: &Arc<dyn Prompter>,
    ) -> Result<Self> {
        let config = Arc::new(client::Config {
            keepalive_interval: Some(settings.keepalive),
            keepalive_max: MISSED_KEEPALIVES,
            nodelay: true,
            ..Default::default()
        });
        let key_received = Arc::new(Notify::new());
        let handler = ClientHandler {
            settings: settings.clone(),
            host_keys: host_keys.clone(),
            prompter: prompter.clone(),
            key_received: key_received.clone(),
        };
        let handshake = async {
            match &via {
                Some(hop) => {
                    let tunnel = hop
                        .handle
                        .channel_open_direct_tcpip(
                            &settings.hostname,
                            settings.port.into(),
                            "127.0.0.1",
                            0,
                        )
                        .await?;
                    client::connect_stream(config, tunnel.into_stream(), handler).await
                }
                None => {
                    let address = (settings.hostname.as_str(), settings.port);
                    let stream = TcpStream::connect(address)
                        .await
                        .map_err(|error| unreachable(settings, explain(&error)))?;
                    let _ = stream.set_nodelay(true);
                    client::connect_stream(config, stream, handler).await
                }
            }
        };
        // The deadline covers the network only: once the server has shown its
        // key, the user may take any time to answer.
        let stalled = async {
            if timeout(CONNECT_TIMEOUT, key_received.notified())
                .await
                .is_ok()
            {
                std::future::pending::<()>().await;
            }
        };
        let mut handle = tokio::select! {
            result = handshake => result?,
            () = stalled => return Err(unreachable(settings, "no answer")),
        };
        auth::authenticate(&mut handle, settings, prompter.as_ref()).await?;
        Ok(Self { handle, _via: via })
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    /// Time the host takes to answer.
    pub async fn ping(&self) -> Result<Duration> {
        let start = Instant::now();
        timeout(CONNECT_TIMEOUT, self.handle.send_ping())
            .await
            .map_err(|_| Error::Timeout)??;
        // A connection that ends resolves the ping too.
        if self.is_closed() {
            return Err(Error::Interrupted);
        }
        Ok(start.elapsed())
    }

    /// Resolves once the connection is over: a request sent while it ends may
    /// never get an answer.
    async fn closed(&self) {
        const STEP: Duration = Duration::from_millis(100);
        while !self.is_closed() {
            tokio::time::sleep(STEP).await;
        }
    }

    /// Servers limit how many sessions run at once on a connection
    /// (`MaxSessions`). Most of ours are short: when there is no room, waits
    /// for one to end.
    pub async fn open_channel(&self) -> Result<Channel<Msg>> {
        let start = Instant::now();
        loop {
            match self.handle.channel_open_session().await {
                Err(russh::Error::ChannelOpenFailure(_)) if start.elapsed() < ROOM_TIMEOUT => {
                    tokio::time::sleep(ROOM_DELAY).await;
                }
                answer => return Ok(answer?),
            }
        }
    }

    /// Connects to an address the host can reach.
    pub async fn open_tcp(&self, address: &str, port: u16) -> Result<TcpChannel> {
        let (reader, writer) = self.open_direct(address, port).await?.split();
        Ok(TcpChannel {
            reader,
            output: Box::pin(writer.make_writer()),
            _closing: CloseOnDrop(Some(writer)),
        })
    }

    /// Connects to an address the host can reach, for a short exchange.
    pub async fn open_stream(&self, address: &str, port: u16) -> Result<ChannelStream<Msg>> {
        Ok(self.open_direct(address, port).await?.into_stream())
    }

    async fn open_direct(&self, address: &str, port: u16) -> Result<Channel<Msg>> {
        let opening = self
            .handle
            .channel_open_direct_tcpip(address, port.into(), "127.0.0.1", 0);
        let answer = tokio::select! {
            answer = timeout(CONNECT_TIMEOUT, opening) => answer,
            () = self.closed() => return Err(Error::Interrupted),
        };
        match answer {
            Ok(Ok(channel)) => Ok(channel),
            Ok(Err(russh::Error::ChannelOpenFailure(reason))) => Err(Error::Tunnel(match reason {
                ChannelOpenFailure::AdministrativelyProhibited => {
                    "This server does not allow tunnels (AllowTcpForwarding in its \
                         sshd_config)"
                        .into()
                }
                _ => format!("Nothing answers on {address}:{port}"),
            })),
            Ok(Err(error)) => Err(error.into()),
            Err(_) => Err(Error::Tunnel(format!("No answer from {address}:{port}"))),
        }
    }

    /// Runs a short command and collects its output.
    pub async fn exec(&self, command: &str) -> Result<Output> {
        self.exec_within(EXEC_TIMEOUT, command).await
    }

    pub async fn exec_within(&self, limit: Duration, command: &str) -> Result<Output> {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let run = self.run(command, |stream, bytes| match stream {
            Stream::Out => stdout.extend_from_slice(bytes),
            Stream::Error => stderr.extend_from_slice(bytes),
        });
        let status = timeout(limit, run).await.map_err(|_| Error::Timeout)??;
        Ok(Output {
            status,
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        })
    }

    /// Runs a command without a terminal and returns its exit status, if it
    /// had the time to give one.
    pub async fn run(
        &self,
        command: &str,
        mut output: impl FnMut(Stream, &[u8]),
    ) -> Result<Option<u32>> {
        let channel = self.open_channel().await?;
        channel.exec(true, command).await?;
        // Nothing to read: programs waiting for input end instead of hanging.
        channel.eof().await?;
        let (mut reader, writer) = channel.split();
        let _closing = CloseOnDrop(Some(writer));
        let mut status = None;
        while let Some(message) = reader.wait().await {
            match message {
                ChannelMsg::Data { data } => output(Stream::Out, &data),
                ChannelMsg::ExtendedData { data, .. } => output(Stream::Error, &data),
                ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                _ => {}
            }
        }
        Ok(status)
    }
}

/// A TCP connection made by the host on our behalf.
pub(crate) struct TcpChannel {
    reader: ChannelReadHalf,
    output: Pin<Box<dyn AsyncWrite + Send>>,
    _closing: CloseOnDrop,
}

impl TcpChannel {
    /// Exchanges everything with `local` until the remote side is done.
    pub async fn copy(mut self, local: impl AsyncRead + AsyncWrite) -> io::Result<()> {
        let (mut from_local, mut to_local) = tokio::io::split(local);
        let (mut waiting, mut received) = tokio::io::simplex(MAX_WAITING_BYTES);
        let receive = async {
            while let Some(message) = self.reader.wait().await {
                match message {
                    ChannelMsg::Data { data } => {
                        timeout(STALL_TIMEOUT, received.write_all(&data)).await??;
                    }
                    ChannelMsg::Eof => received.shutdown().await?,
                    _ => {}
                }
            }
            received.shutdown().await
        };
        let deliver = async {
            tokio::io::copy(&mut waiting, &mut to_local).await?;
            to_local.shutdown().await
        };
        let send = async {
            tokio::io::copy(&mut from_local, &mut self.output).await?;
            self.output.shutdown().await
        };
        let sent = async {
            match send.await {
                Ok(()) => pending().await,
                Err(error) => Err(error),
            }
        };
        tokio::select! {
            ended = async { tokio::try_join!(receive, deliver) } => ended.map(|_| ()),
            broken = sent => broken,
        }
    }
}

/// Closes a channel when it is abandoned: the host would go on sending data
/// otherwise.
struct CloseOnDrop(Option<ChannelWriteHalf<Msg>>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        if let (Some(writer), Ok(runtime)) = (self.0.take(), runtime::Handle::try_current()) {
            runtime.spawn(async move { writer.close().await });
        }
    }
}

fn unreachable(settings: &HostSettings, reason: impl Into<String>) -> Error {
    Error::Unreachable {
        target: format!("{}:{}", settings.hostname, settings.port),
        reason: reason.into(),
    }
}

/// Words common network failures ourselves: the system's are long and localised.
pub(crate) fn explain(error: &io::Error) -> String {
    const WSAHOST_NOT_FOUND: i32 = 11001;
    let reason = match error.kind() {
        ErrorKind::ConnectionRefused => "connection refused",
        ErrorKind::TimedOut => "no answer",
        ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable => "no route to the host",
        _ if error.raw_os_error() == Some(WSAHOST_NOT_FOUND) => "unknown host name",
        _ => return error.to_string(),
    };
    reason.to_owned()
}

struct ClientHandler {
    settings: HostSettings,
    host_keys: HostKeyStore,
    prompter: Arc<dyn Prompter>,
    key_received: Arc<Notify>,
}

impl client::Handler for ClientHandler {
    type Error = Error;

    async fn check_server_key(&mut self, presented: &PublicKeyOrCertificate) -> Result<bool> {
        self.key_received.notify_one();
        let HostSettings {
            alias,
            hostname,
            port,
            ..
        } = &self.settings;
        let PublicKeyOrCertificate::PublicKey { key, .. } = presented else {
            return Err(Error::UnsupportedOption {
                host: alias.clone(),
                option: "Host certificate authentication",
            });
        };
        match self.host_keys.check(hostname, *port, key)? {
            Verdict::Trusted => return Ok(true),
            Verdict::Changed(file) => {
                return Err(Error::HostKeyChanged {
                    host: alias.clone(),
                    file: file.display().to_string(),
                });
            }
            Verdict::Unknown => {}
        }
        match self.settings.unknown_host_key {
            UnknownHostKey::Accept => {}
            UnknownHostKey::Reject => return Err(Error::HostKeyRejected(alias.clone())),
            UnknownHostKey::Ask => {
                let question = HostKeyQuestion {
                    host: alias.clone(),
                    algorithm: key.algorithm().to_string(),
                    fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
                };
                if !self.prompter.trust_host_key(question).await {
                    return Err(Error::Cancelled);
                }
            }
        }
        self.host_keys.remember(hostname, *port, key)?;
        Ok(true)
    }
}
