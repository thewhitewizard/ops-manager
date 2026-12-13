use std::{
    io::{self, ErrorKind},
    sync::Arc,
    time::Duration,
};

use russh::{
    Channel, ChannelMsg, ChannelWriteHalf,
    client::{self, Handle, Msg},
    keys::{HashAlg, PublicKeyOrCertificate},
};
use tokio::{net::TcpStream, runtime, sync::Notify, time::timeout};

use crate::{
    Error, HostKeyQuestion, HostKeyStore, Prompter, Result, auth,
    host_keys::Verdict,
    ssh_config::{HostSettings, UnknownHostKey},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const EXEC_TIMEOUT: Duration = Duration::from_secs(20);
const MISSED_KEEPALIVES: usize = 3;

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

    pub async fn open_channel(&self) -> Result<Channel<Msg>> {
        Ok(self.handle.channel_open_session().await?)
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

/// Closes a channel when its command is abandoned: the host would go on sending
/// its output otherwise.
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
fn explain(error: &io::Error) -> String {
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
