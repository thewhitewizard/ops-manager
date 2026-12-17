//! A port of this computer leading to a database a host can reach.
//!
//! The MongoDB driver makes its connections itself and cannot be handed an SSH
//! channel. It is given this port instead: on the loopback interface only,
//! chosen by the system, and closed with the session.

use std::{net::Ipv4Addr, sync::Arc, time::Duration};

use tokio::{net::TcpListener, task::JoinHandle, task::JoinSet};

use crate::{Result, route::Route};

pub(super) struct Relay {
    pub port: u16,
    task: JoinHandle<()>,
}

impl Relay {
    pub async fn start(route: Route) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let route = Arc::new(route);
        let task = tokio::spawn(async move {
            // Dropped with the task: every connection ends with the session.
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => match accepted {
                        Ok((socket, _)) => {
                            let route = route.clone();
                            connections.spawn(async move {
                                let _ = socket.set_nodelay(true);
                                match route.dial().await {
                                    Ok(channel) => {
                                        let _ = channel.copy(socket).await;
                                    }
                                    Err(error) => {
                                        tracing::debug!("a database relay could not connect: {error}");
                                    }
                                }
                            });
                        }
                        Err(error) => {
                            tracing::warn!("a database relay could not accept a connection: {error}");
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    },
                    Some(_) = connections.join_next(), if !connections.is_empty() => {}
                }
            }
        });
        Ok(Self { port, task })
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}
