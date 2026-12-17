//! How to get from this computer to an address a host can reach.
//!
//! A route holds the connection to its host. When that connection is lost, the
//! next use opens it again with a prompter that declines every question, and
//! not more than once every 10 seconds: nobody asked for it, and repeated
//! failed logins can get this computer banned.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    Error, Result,
    connection::TcpChannel,
    tunnel::Target,
    workspace::{Attendance, Link, Workspace},
};

/// A browser opens many connections at once: they share one lookup. It is kept
/// for a short while, as a container may come back with another address.
const ADDRESS_LIFETIME: Duration = Duration::from_secs(5);
/// Pages that refresh themselves must not turn into a storm of logins.
const RETRY_DELAY: Duration = Duration::from_secs(10);

pub(crate) struct Route {
    workspace: Arc<Workspace>,
    alias: String,
    target: Target,
    state: tokio::sync::Mutex<State>,
}

struct State {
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
    /// Connects to the host, asking the user what it needs to know, and
    /// checks that the target answers.
    pub async fn open(workspace: Arc<Workspace>, alias: &str, target: Target) -> Result<Self> {
        target.check()?;
        let link = workspace.link(alias, Attendance::Attended).await?;
        let route = Self {
            workspace,
            alias: alias.to_owned(),
            target,
            state: tokio::sync::Mutex::new(State {
                link: Some(link),
                address: None,
                failure: None,
            }),
        };
        // Better to fail now than later.
        drop(route.dial().await?);
        Ok(route)
    }

    pub fn alias(&self) -> &str {
        &self.alias
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn is(&self, alias: &str, target: &Target) -> bool {
        self.alias == alias && self.target == *target
    }

    pub async fn dial(&self) -> Result<TcpChannel> {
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

    async fn reach(&self, state: &mut State) -> Result<Arc<Link>> {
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
}
