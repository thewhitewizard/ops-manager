//! A session on a Postgres server.
//!
//! The client talks through a stream made by Ops Manager: a socket of this
//! computer, or an SSH channel of the host. Statements are sent with the simple
//! protocol, which runs several at once and gives every value as text.

use std::{
    error::Error as _,
    future::poll_fn,
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::{Duration, Instant},
};

use futures_util::{StreamExt, pin_mut};
use serde::Serialize;
use tokio::{
    io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf},
    net::TcpStream,
    time::timeout,
};
use tokio_postgres::{
    AsyncMessage, Client, Config, Connection, NoTls, SimpleQueryMessage,
    config::SslMode,
    error::SqlState,
    tls::{MakeTlsConnect, TlsConnect},
};
use tokio_postgres_rustls::MakeRustlsConnect;

use super::{Database, Tls, tls};
use crate::{
    Error, Result,
    connection::explain,
    route::Route,
    tunnel::Target,
    workspace::{Workspace, lock},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Rows kept from each statement; the query is stopped past them.
const MAX_ROWS: usize = 10_000;
/// Text kept from one value.
const MAX_VALUE: usize = 64 * 1024;
/// Text kept from all the rows of a run.
const MAX_TEXT: usize = 64 * 1024 * 1024;
/// Room for the server to send ahead while the client reads.
const PIPE_SIZE: usize = 256 * 1024;
const MAX_NOTICES: usize = 200;

/// What a client reads and writes. A concrete type: futures holding a trait
/// object here could not be proven to be `Send`.
pub(super) enum Stream {
    Socket(TcpStream),
    Channel(DuplexStream),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Socket(socket) => Pin::new(socket).poll_read(context, buffer),
            Self::Channel(pipe) => Pin::new(pipe).poll_read(context, buffer),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Socket(socket) => Pin::new(socket).poll_write(context, bytes),
            Self::Channel(pipe) => Pin::new(pipe).poll_write(context, bytes),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Socket(socket) => Pin::new(socket).poll_flush(context),
            Self::Channel(pipe) => Pin::new(pipe).poll_flush(context),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Socket(socket) => Pin::new(socket).poll_shutdown(context),
            Self::Channel(pipe) => Pin::new(pipe).poll_shutdown(context),
        }
    }
}
type Encrypted = <MakeRustlsConnect as MakeTlsConnect<Stream>>::TlsConnect;

/// What a run of statements gave.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// One for each statement that ended, in order.
    pub results: Vec<ResultSet>,
    /// Why the statement after them failed.
    pub error: Option<QueryError>,
    /// What the server said along the way, such as `RAISE NOTICE`.
    pub notices: Vec<String>,
    /// Whether it was stopped once enough rows were received.
    pub cut: bool,
    pub milliseconds: u64,
}

/// The rows of one statement, or how many it changed.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultSet {
    /// Empty for statements that return no rows.
    pub columns: Vec<String>,
    /// Values as Postgres writes them; `None` is NULL.
    pub rows: Vec<Vec<Option<String>>>,
    /// Rows returned or changed, as the server counts them.
    pub count: u64,
    /// Whether rows were left out.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryError {
    pub message: String,
    pub detail: Option<String>,
    pub hint: Option<String>,
    /// Character where the error is, counted from 1 in the text sent.
    pub position: Option<u32>,
    /// The SQLSTATE code, such as `42P01`.
    pub code: Option<String>,
}

/// How the stream to the server is made.
enum Way {
    Direct { host: String, port: u16 },
    Through(Route),
}

impl Way {
    async fn dial(&self) -> Result<Stream> {
        match self {
            Self::Direct { host, port } => {
                let connecting = TcpStream::connect((host.clone(), *port));
                let socket = match timeout(CONNECT_TIMEOUT, connecting).await {
                    Ok(Ok(socket)) => socket,
                    Ok(Err(error)) => return Err(unreachable(host, *port, explain(&error))),
                    Err(_) => return Err(unreachable(host, *port, "no answer".into())),
                };
                let _ = socket.set_nodelay(true);
                Ok(Stream::Socket(socket))
            }
            Self::Through(route) => {
                let channel = route.dial().await?;
                // The channel has to be read whatever the client does, or the
                // whole SSH connection waits: the tunnels know how.
                let (ours, theirs) = tokio::io::duplex(PIPE_SIZE);
                tokio::spawn(async move {
                    let _ = channel.copy(theirs).await;
                });
                Ok(Stream::Channel(ours))
            }
        }
    }
}

/// A client, and what its server said besides answers.
struct Live {
    client: Arc<Client>,
    notices: Arc<Mutex<Vec<String>>>,
}

pub(super) struct Session {
    database: Database,
    password: Option<String>,
    way: Way,
    live: tokio::sync::Mutex<Live>,
    server: String,
}

impl Session {
    pub async fn open(
        workspace: &Arc<Workspace>,
        database: &Database,
        password: Option<String>,
    ) -> Result<Self> {
        let way = match (&database.via, &database.target) {
            (None, Target::Address { host, port }) => Way::Direct {
                host: host.trim().to_owned(),
                port: *port,
            },
            (None, Target::Container { .. }) => return Err(Error::Missing("a host")),
            (Some(alias), target) => {
                Way::Through(Route::open(workspace.clone(), alias, target.clone()).await?)
            }
        };
        let live = connect(database, password.as_deref(), &way).await?;
        let server = server_version(&live.client).await;
        Ok(Self {
            database: database.clone(),
            password,
            way,
            live: tokio::sync::Mutex::new(live),
            server,
        })
    }

    /// Such as `PostgreSQL 17.2`.
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The client, connected again if the connection was lost.
    pub async fn client(&self) -> Result<Arc<Client>> {
        Ok(self.live().await?.0)
    }

    async fn live(&self) -> Result<(Arc<Client>, Arc<Mutex<Vec<String>>>)> {
        let mut live = self.live.lock().await;
        if live.client.is_closed() {
            *live = connect(&self.database, self.password.as_deref(), &self.way).await?;
        }
        Ok((live.client.clone(), live.notices.clone()))
    }

    pub async fn run(&self, sql: &str) -> Result<Outcome> {
        let (client, notices) = self.live().await?;
        lock(&notices).clear();
        let started = Instant::now();
        let mut outcome = Outcome::default();
        let mut current: Option<ResultSet> = None;
        let mut text = 0;
        let mut cancelled = false;
        match client.simple_query_raw(sql).await {
            Err(error) => outcome.error = Some(query_error(&error)),
            Ok(stream) => {
                pin_mut!(stream);
                while let Some(message) = stream.next().await {
                    match message {
                        Ok(SimpleQueryMessage::RowDescription(columns)) => {
                            let columns = columns.iter().map(|c| c.name().to_owned()).collect();
                            current = Some(ResultSet {
                                columns,
                                ..ResultSet::default()
                            });
                        }
                        Ok(SimpleQueryMessage::Row(row)) => {
                            let set = current.get_or_insert_with(|| ResultSet {
                                columns: row.columns().iter().map(|c| c.name().into()).collect(),
                                ..ResultSet::default()
                            });
                            if set.rows.len() >= MAX_ROWS || text >= MAX_TEXT {
                                set.truncated = true;
                                if !cancelled {
                                    cancelled = true;
                                    outcome.cut = true;
                                    // The rest would only cross the network to be dropped.
                                    let _ = self.cancel_on(&client).await;
                                }
                                continue;
                            }
                            let values = (0..row.len())
                                .map(|index| {
                                    let value = row.get(index).map(shorten);
                                    text += value.as_ref().map_or(0, String::len);
                                    value
                                })
                                .collect();
                            set.rows.push(values);
                        }
                        Ok(SimpleQueryMessage::CommandComplete(count)) => {
                            let mut set = current.take().unwrap_or_default();
                            set.count = count;
                            outcome.results.push(set);
                        }
                        Ok(_) => {}
                        Err(error) => {
                            let stopped = error.code() == Some(&SqlState::QUERY_CANCELED);
                            if cancelled && stopped {
                                outcome.results.extend(current.take());
                            } else {
                                outcome.error = Some(query_error(&error));
                            }
                            break;
                        }
                    }
                }
            }
        }
        // Notices arrive before the end of the statement that raised them.
        outcome.notices = std::mem::take(&mut *lock(&notices));
        outcome.milliseconds = started.elapsed().as_millis().try_into().unwrap_or(u64::MAX);
        Ok(outcome)
    }

    pub async fn cancel(&self) -> Result<()> {
        let client = self.live.lock().await.client.clone();
        self.cancel_on(&client).await
    }

    /// The server is asked on a connection of its own.
    async fn cancel_on(&self, client: &Client) -> Result<()> {
        let token = client.cancel_token();
        let stream = self.way.dial().await?;
        let sent = match self.database.tls {
            Tls::Off => token.cancel_query_raw(stream, NoTls).await,
            Tls::Required | Tls::Verified => {
                let connector = connector(&self.database)?;
                token.cancel_query_raw(stream, connector).await
            }
        };
        sent.map_err(failure)
    }
}

async fn connect(database: &Database, password: Option<&str>, way: &Way) -> Result<Live> {
    let mut config = Config::new();
    let name = database.database.trim();
    config
        .user(database.user.trim())
        .dbname(if name.is_empty() {
            database.user.trim()
        } else {
            name
        })
        .application_name("Ops Manager")
        .ssl_mode(match database.tls {
            Tls::Off => SslMode::Disable,
            Tls::Required | Tls::Verified => SslMode::Require,
        });
    if let Some(password) = password {
        config.password(password);
    }
    let stream = way.dial().await?;
    let live = match database.tls {
        Tls::Off => handshake(&config, stream, NoTls).await?,
        Tls::Required | Tls::Verified => handshake(&config, stream, connector(database)?).await?,
    };
    // Set after connecting rather than in the startup options, which
    // connection poolers refuse.
    if !database.writable {
        let statement = "SET default_transaction_read_only = on";
        live.client
            .batch_execute(statement)
            .await
            .map_err(failure)?;
    }
    Ok(live)
}

/// Encrypts a connection to the server of `database`.
fn connector(database: &Database) -> Result<Encrypted> {
    let mut maker = MakeRustlsConnect::new(tls::config(database.tls == Tls::Verified));
    MakeTlsConnect::<Stream>::make_tls_connect(&mut maker, name_of(database))
        .map_err(|error| Error::Database(error.to_string()))
}

/// The name a certificate has to be for.
fn name_of(database: &Database) -> &str {
    match &database.target {
        Target::Address { host, .. } => host.trim(),
        Target::Container { name, .. } => name.as_str(),
    }
}

async fn handshake<T>(config: &Config, stream: Stream, tls: T) -> Result<Live>
where
    T: TlsConnect<Stream>,
    T::Stream: Send + 'static,
{
    let connecting = config.connect_raw(stream, tls);
    let (client, connection) = timeout(CONNECT_TIMEOUT, connecting)
        .await
        .map_err(|_| Error::Database("The database server did not answer in time".into()))?
        .map_err(failure)?;
    let notices = Arc::new(Mutex::new(Vec::new()));
    tokio::spawn(drive(connection, notices.clone()));
    Ok(Live {
        client: Arc::new(client),
        notices,
    })
}

/// Reads what the server sends until the connection ends, keeping notices.
async fn drive<S, T>(mut connection: Connection<S, T>, notices: Arc<Mutex<Vec<String>>>)
where
    S: AsyncRead + AsyncWrite + Unpin,
    T: AsyncRead + AsyncWrite + Unpin,
{
    while let Some(message) = poll_fn(|context| connection.poll_message(context)).await {
        match message {
            Ok(AsyncMessage::Notice(notice)) => {
                let mut notices = lock(&notices);
                if notices.len() < MAX_NOTICES {
                    notices.push(format!("{}: {}", notice.severity(), notice.message()));
                }
            }
            Ok(_) => {}
            Err(error) => {
                tracing::debug!("a database connection ended: {error}");
                break;
            }
        }
    }
}

/// `show server_version` says `17.2 (Debian 17.2-1.pgdg120+1)`.
async fn server_version(client: &Client) -> String {
    let rows = client.simple_query("show server_version").await;
    let version = rows.ok().and_then(|messages| {
        messages.into_iter().find_map(|message| match message {
            SimpleQueryMessage::Row(row) => row.get(0).map(str::to_owned),
            _ => None,
        })
    });
    match version.as_deref().and_then(|v| v.split_whitespace().next()) {
        Some(number) => format!("PostgreSQL {number}"),
        None => "PostgreSQL".into(),
    }
}

pub(super) fn shorten(value: &str) -> String {
    if value.len() <= MAX_VALUE {
        return value.to_owned();
    }
    let mut end = MAX_VALUE;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &value[..end])
}

fn unreachable(host: &str, port: u16, reason: String) -> Error {
    Error::Unreachable {
        target: format!("{host}:{port}"),
        reason,
    }
}

fn query_error(error: &tokio_postgres::Error) -> QueryError {
    match error.as_db_error() {
        Some(db) => QueryError {
            message: db.message().to_owned(),
            detail: db.detail().map(str::to_owned),
            hint: db.hint().map(str::to_owned),
            position: match db.position() {
                Some(tokio_postgres::error::ErrorPosition::Original(at)) => Some(*at),
                _ => None,
            },
            code: Some(db.code().code().to_owned()),
        },
        None => QueryError {
            message: describe(error),
            detail: None,
            hint: None,
            position: None,
            code: None,
        },
    }
}

/// Words a failure to connect or to talk to the server.
fn failure(error: tokio_postgres::Error) -> Error {
    if let Some(db) = error.as_db_error() {
        let code = db.code();
        let login = [
            SqlState::INVALID_PASSWORD,
            SqlState::INVALID_AUTHORIZATION_SPECIFICATION,
        ];
        return if login.contains(code) {
            Error::DatabaseLogin(db.message().to_owned())
        } else {
            Error::Database(db.message().to_owned())
        };
    }
    let text = describe(&error);
    if text.contains("password missing") {
        return Error::DatabaseLogin("This database asks for a password".into());
    }
    Error::Database(text)
}

/// The innermost reason, without the prefixes of the library.
fn describe(error: &tokio_postgres::Error) -> String {
    if let Some(io) = error
        .source()
        .and_then(|source| source.downcast_ref::<io::Error>())
    {
        return match io.kind() {
            io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset => {
                "The database server closed the connection".into()
            }
            _ => io.to_string(),
        };
    }
    if error.is_closed() {
        return "The connection to the database server was lost".into();
    }
    // Such as "invalid configuration", with the useful part below.
    match error.source() {
        Some(source) => source.to_string(),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_values_are_cut_between_characters() {
        let value = "é".repeat(MAX_VALUE);
        let short = shorten(&value);
        assert!(short.len() <= MAX_VALUE + '…'.len_utf8());
        assert!(short.ends_with('…'));
        assert_eq!(shorten("abc"), "abc");
    }
}
