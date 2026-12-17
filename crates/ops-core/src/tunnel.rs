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
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::{
    net::{TcpListener, TcpSocket, TcpStream},
    task::{AbortHandle, JoinSet},
};

use crate::{
    Error, Result,
    docker::ContainerName,
    route::Route,
    workspace::{Workspace, lock},
};

pub type TunnelId = u32;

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
    pub(crate) fn port(&self) -> u16 {
        match self {
            Self::Address { port, .. } | Self::Container { port, .. } => *port,
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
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
    way: Arc<Way>,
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
            alias: self.way.route.alias().to_owned(),
            target: self.way.route.target().clone(),
            local_port: self.local_port,
            problem: lock(&self.way.problem).clone(),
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
        // Better to fail now than in the browser.
        let route = Route::open(self.workspace.clone(), alias, target.clone()).await?;
        let way = Arc::new(Way {
            route,
            problem: Mutex::default(),
        });
        let listener = Listener::bind(target.port()).await?;
        let local_port = listener.port;

        let mut open = lock(&self.open);
        let twin = open
            .iter()
            .find(|(_, open)| open.way.route.is(alias, &target));
        if let Some((id, twin)) = twin {
            return Ok(twin.describe(*id));
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let task = tokio::spawn(serve(listener, way.clone())).abort_handle();
        let added = Open {
            way,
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

/// A route, and what went wrong on it last.
struct Way {
    route: Route,
    problem: Mutex<Option<String>>,
}

impl Way {
    /// Carries one connection until either side ends it.
    async fn carry(self: Arc<Self>, mut local: TcpStream) {
        let dialled = self.route.dial().await;
        *lock(&self.problem) = dialled.as_ref().err().map(ToString::to_string);
        if let Ok(remote) = dialled {
            let _ = local.set_nodelay(true);
            let _ = remote.copy(&mut local).await;
        }
    }
}

async fn serve(listener: Listener, way: Arc<Way>) {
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
                connections.spawn(way.clone().carry(local));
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
