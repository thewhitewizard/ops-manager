//! Ports of a host, or of its containers, made reachable from this computer.
//!
//! A tunnel listens on the loopback interface only and opens one SSH channel
//! for each connection it receives. It keeps the connection to its host alive,
//! and opens it again when it is needed after a network cut.

use std::{
    collections::BTreeMap,
    future::pending,
    io,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::{
    net::{TcpListener, TcpSocket, TcpStream},
    task::{AbortHandle, JoinSet},
};

use crate::{
    Error, Result,
    connection::TcpChannel,
    docker::ContainerName,
    workspace::{Attendance, Link, Workspace, lock},
};

pub type TunnelId = u32;

/// A browser opens many connections at once: they share one lookup. It is kept
/// for a short while, as a container may come back with another address.
const ADDRESS_LIFETIME: Duration = Duration::from_secs(5);
/// Pages that refresh themselves must not turn into a storm of logins.
const RETRY_DELAY: Duration = Duration::from_secs(10);
/// Leads to 15432 when 5432 is taken.
const FALLBACK_OFFSET: u16 = 10_000;

/// What a tunnel leads to, seen from the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Target {
    Address {
        host: String,
        port: u16,
    },
    /// A port the container does not publish.
    Container {
        name: ContainerName,
        port: u16,
    },
}

impl Target {
    fn port(&self) -> u16 {
        match self {
            Self::Address { port, .. } | Self::Container { port, .. } => *port,
        }
    }

    fn check(&self) -> Result<()> {
        if self.port() == 0 {
            return Err(Error::Missing("a port"));
        }
        match self {
            Self::Address { host, .. } if host.trim().is_empty() => {
                Err(Error::Missing("an address"))
            }
            _ => Ok(()),
        }
    }
}

/// An open tunnel, as shown to the user.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tunnel {
    pub id: TunnelId,
    pub alias: String,
    pub target: Target,
    /// Where it listens on this computer.
    pub local_port: u16,
    /// Why the last connection through it failed.
    pub problem: Option<String>,
}

/// The tunnels open on every host. They close when dropped.
pub struct Tunnels {
    workspace: Arc<Workspace>,
    open: Mutex<BTreeMap<TunnelId, Open>>,
    next: AtomicU32,
}

struct Open {
    route: Arc<Route>,
    local_port: u16,
    task: AbortHandle,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Open {
    fn describe(&self, id: TunnelId) -> Tunnel {
        Tunnel {
            id,
            alias: self.route.alias.clone(),
            target: self.route.target.clone(),
            local_port: self.local_port,
            problem: lock(&self.route.problem).clone(),
        }
    }
}

impl Tunnels {
    pub fn new(workspace: Arc<Workspace>) -> Self {
        Self {
            workspace,
            open: Mutex::default(),
            next: AtomicU32::new(1),
        }
    }

    pub fn list(&self) -> Vec<Tunnel> {
        let open = lock(&self.open);
        open.iter().map(|(id, open)| open.describe(*id)).collect()
    }

    /// Opens a tunnel, connecting to the host if needed, or returns the one
    /// that already leads there.
    pub async fn open(&self, alias: &str, target: Target) -> Result<Tunnel> {
        target.check()?;
        if let Some(tunnel) = self.find(alias, &target) {
            return Ok(tunnel);
        }
        let link = self.workspace.link(alias, Attendance::Attended).await?;
        let route = Arc::new(Route {
            workspace: self.workspace.clone(),
            alias: alias.to_owned(),
            target: target.clone(),
            state: tokio::sync::Mutex::new(RouteState {
                link: Some(link),
                address: None,
                failure: None,
            }),
            problem: Mutex::default(),
        });
        // Better to fail now than in the browser.
        drop(route.dial().await?);
        let listener = Listener::bind(target.port()).await?;
        let local_port = listener.port;

        let mut open = lock(&self.open);
        let twin = open.iter().find(|(_, open)| open.route.is(alias, &target));
        if let Some((id, twin)) = twin {
            return Ok(twin.describe(*id));
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let task = tokio::spawn(serve(listener, route.clone())).abort_handle();
        let added = Open {
            route,
            local_port,
            task,
        };
        let tunnel = added.describe(id);
        open.insert(id, added);
        Ok(tunnel)
    }

    /// Closes a tunnel and the connections going through it.
    pub fn close(&self, id: TunnelId) {
        // Bound first so the tunnel is dropped once the lock is released.
        let closed = lock(&self.open).remove(&id);
        drop(closed);
    }

    pub fn close_all(&self) {
        let closed = std::mem::take(&mut *lock(&self.open));
        drop(closed);
    }

    fn find(&self, alias: &str, target: &Target) -> Option<Tunnel> {
        self.list()
            .into_iter()
            .find(|tunnel| tunnel.alias == alias && tunnel.target == *target)
    }
}

/// How to get from this computer to a target.
struct Route {
    workspace: Arc<Workspace>,
    alias: String,
    target: Target,
    state: tokio::sync::Mutex<RouteState>,
    problem: Mutex<Option<String>>,
}

struct RouteState {
    link: Option<Arc<Link>>,
    /// Address of the container, and when it was read.
    address: Option<(String, Instant)>,
    failure: Option<Failure>,
}

/// Why the host could not be reached again.
struct Failure {
    message: String,
    at: Instant,
    /// Trying again is pointless until the user connects.
    needs_user: bool,
}

impl Route {
    fn is(&self, alias: &str, target: &Target) -> bool {
        self.alias == alias && self.target == *target
    }

    async fn dial(&self) -> Result<TcpChannel> {
        match self.try_dial().await {
            // The connection ended under us: there may be another one now.
            Err(Error::Interrupted) => self.try_dial().await,
            result => result,
        }
    }

    async fn try_dial(&self) -> Result<TcpChannel> {
        let (link, address) = self.locate().await?;
        link.connection.open_tcp(&address, self.target.port()).await
    }

    /// Finds the connection to use and the address to ask for.
    async fn locate(&self) -> Result<(Arc<Link>, String)> {
        let mut state = self.state.lock().await;
        let link = self.reach(&mut state).await?;
        let address = match (&self.target, &state.address) {
            (Target::Address { host, .. }, _) => host.trim().to_owned(),
            (_, Some((address, read))) if read.elapsed() < ADDRESS_LIFETIME => address.clone(),
            (Target::Container { name, .. }, _) => {
                let address = link.engine.address(&link.connection, name).await?;
                state.address = Some((address.clone(), Instant::now()));
                address
            }
        };
        Ok((link, address))
    }

    async fn reach(&self, state: &mut RouteState) -> Result<Arc<Link>> {
        if let Some(link) = &state.link
            && !link.connection.is_closed()
        {
            return Ok(link.clone());
        }
        // A shell may have connected again in the meantime.
        let link = match self.workspace.connected(&self.alias).await {
            Ok(link) => link,
            Err(_) => {
                if let Some(failure) = &state.failure
                    && (failure.needs_user || failure.at.elapsed() < RETRY_DELAY)
                {
                    return Err(Error::Tunnel(failure.message.clone()));
                }
                // Nobody asked for this connection: never open a dialog.
                let attempt = self.workspace.link(&self.alias, Attendance::Unattended);
                attempt.await.map_err(|error| {
                    let message = match &error {
                        Error::Unattended(host) => {
                            format!("{host} needs your answer to connect again: open a shell on it")
                        }
                        error => error.to_string(),
                    };
                    state.failure = Some(Failure {
                        message: message.clone(),
                        at: Instant::now(),
                        needs_user: error.needs_user(),
                    });
                    Error::Tunnel(message)
                })?
            }
        };
        state.failure = None;
        state.link = Some(link.clone());
        Ok(link)
    }

    /// Carries one connection until either side ends it.
    async fn carry(self: Arc<Self>, mut local: TcpStream) {
        let dialled = self.dial().await;
        *lock(&self.problem) = dialled.as_ref().err().map(ToString::to_string);
        if let Ok(remote) = dialled {
            let _ = local.set_nodelay(true);
            let _ = remote.copy(&mut local).await;
        }
    }
}

async fn serve(listener: Listener, route: Arc<Route>) {
    const PAUSE: Duration = Duration::from_millis(100);
    // Dropped with this task, which ends the connections too.
    let mut connections = JoinSet::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            Some(_) = connections.join_next() => continue,
        };
        match accepted {
            Ok(local) => {
                connections.spawn(route.clone().carry(local));
            }
            Err(error) => {
                tracing::warn!("a tunnel could not accept a connection: {error}");
                tokio::time::sleep(PAUSE).await;
            }
        }
    }
}

/// Listens on both loopback addresses, as `localhost` can mean either.
struct Listener {
    v4: TcpListener,
    v6: Option<TcpListener>,
    port: u16,
}

impl Listener {
    /// Uses `preferred` when nothing else does, then a port easy to recognise
    /// that stays the same from one time to the next, then any free port.
    async fn bind(preferred: u16) -> io::Result<Self> {
        let mut bound = None;
        for port in [Some(preferred), preferred.checked_add(FALLBACK_OFFSET)] {
            if let Some(port) = port.filter(|port| bound.is_none() && is_free(*port)) {
                bound = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await.ok();
            }
        }
        let v4 = match bound {
            Some(listener) => listener,
            None => TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?,
        };
        let port = v4.local_addr()?.port();
        let v6 = TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await.ok();
        Ok(Self { v4, v6, port })
    }

    async fn accept(&self) -> io::Result<TcpStream> {
        let v6 = async {
            match &self.v6 {
                Some(listener) => listener.accept().await,
                None => pending().await,
            }
        };
        let (stream, _) = tokio::select! {
            accepted = self.v4.accept() => accepted?,
            accepted = v6 => accepted?,
        };
        Ok(stream)
    }
}

/// Whether no program of this computer listens on a port, on any address.
/// Windows would otherwise let a tunnel take the place of a local server.
fn is_free(port: u16) -> bool {
    let addresses: [SocketAddr; 4] = [
        (Ipv4Addr::UNSPECIFIED, port).into(),
        (Ipv4Addr::LOCALHOST, port).into(),
        (Ipv6Addr::UNSPECIFIED, port).into(),
        (Ipv6Addr::LOCALHOST, port).into(),
    ];
    // Bound without listening, which would make a firewall ask questions.
    addresses.into_iter().all(|address| {
        let socket = match address {
            SocketAddr::V4(_) => TcpSocket::new_v4(),
            SocketAddr::V6(_) => TcpSocket::new_v6(),
        };
        let Ok(socket) = socket else { return true };
        #[cfg(unix)]
        let _ = socket.set_reuseaddr(true);
        match socket.bind(address) {
            Ok(()) => true,
            // Without IPv6, nobody listens there.
            Err(error) => error.kind() == io::ErrorKind::AddrNotAvailable,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn leaves_the_ports_of_other_programs_alone() {
        for address in ["0.0.0.0:0", "127.0.0.1:0", "[::1]:0"] {
            let Ok(other) = TcpListener::bind(address).await else {
                continue;
            };
            let taken = other.local_addr().unwrap().port();
            let listener = Listener::bind(taken).await.unwrap();
            assert_ne!(listener.port, taken, "{address}");
        }
        let free = Listener::bind(0).await.unwrap().port;
        assert_eq!(Listener::bind(free).await.unwrap().port, free);
    }

    #[test]
    fn refuses_incomplete_targets() {
        let address = |host: &str, port| {
            let host = host.into();
            Target::Address { host, port }.check()
        };
        assert!(address("localhost", 80).is_ok());
        assert!(address(" ", 80).is_err());
        assert!(address("localhost", 0).is_err());
    }
}
