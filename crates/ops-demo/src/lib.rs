//! A throwaway SSH server that pretends to be a Docker host.
//!
//! It lets Ops Manager be developed, tested and shown without touching a real
//! machine. It only listens on the loopback interface.

mod disk;
mod docker;
pub mod files;
pub mod mongo;
pub mod postgres;
mod pty;
mod server;
mod sessions;
mod tmux;
mod usage;

use std::{io, sync::Arc, time::Duration};

use russh::{
    MethodKind, MethodSet,
    keys::{Algorithm, PrivateKey, PublicKey},
    server::Server as _,
};
use tokio::{net::TcpListener, task::JoinHandle};

/// What a client gets when it asks for a shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellMode {
    /// A real local shell in a pseudo-terminal.
    Local,
    /// Echoes its input and obeys `cd`, `exit`, `size`, `flood` and `hang up`.
    Scripted,
}

/// How clients prove who they are.
#[derive(Debug, Clone)]
pub enum Login {
    Key(PublicKey),
    Password(String),
}

#[derive(Debug, Clone)]
pub struct Options {
    pub name: String,
    pub login: Login,
    pub shell: ShellMode,
    /// Whether Docker refuses to answer without sudo.
    pub docker_needs_sudo: bool,
    /// Whether tmux is installed.
    pub tmux: bool,
    /// How many sessions may run at once on a connection, as `MaxSessions`.
    pub max_sessions: usize,
    /// Port of this computer where the database container really answers.
    pub postgres: Option<u16>,
    /// The same, for the MongoDB container.
    pub mongo: Option<u16>,
    /// Whether it passes connections on, as `AllowTcpForwarding`.
    pub forwarding: bool,
}

/// A running server, stopped when dropped.
pub struct DemoHost {
    pub port: u16,
    task: JoinHandle<()>,
}

impl DemoHost {
    /// Starts a server on `port`, or on a free one when it is 0.
    pub async fn start(options: Options, port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        let port = listener.local_addr()?.port();
        let method = match options.login {
            Login::Key(_) => MethodKind::PublicKey,
            Login::Password(_) => MethodKind::Password,
        };
        let config = Arc::new(russh::server::Config {
            methods: MethodSet::from([method].as_slice()),
            keys: vec![generate_key()],
            auth_rejection_time: Duration::from_millis(50),
            nodelay: true,
            ..Default::default()
        });
        let mut server = server::Server::new(options);
        let task = tokio::spawn(async move {
            let _ = server.run_on_socket(config, &listener).await;
        });
        Ok(Self { port, task })
    }
}

impl Drop for DemoHost {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub fn generate_key() -> PrivateKey {
    PrivateKey::random(&mut russh::keys::key::safe_rng(), Algorithm::Ed25519)
        .expect("Ed25519 keys can always be generated")
}
