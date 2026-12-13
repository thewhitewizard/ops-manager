use std::io;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Failures worded for the person reading them in the UI.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("No host named “{0}” in the SSH configuration")]
    UnknownHost(String),

    #[error("{option} is not supported yet (host “{host}”)")]
    UnsupportedOption { host: String, option: &'static str },

    #[error("Cannot reach {target}: {reason}")]
    Unreachable { target: String, reason: String },

    #[error(
        "The host key of {host} has changed. Someone may be intercepting the connection, or the \
         server was reinstalled. Remove the old key from {file} to trust the new one."
    )]
    HostKeyChanged { host: String, file: String },

    #[error("{0} is not a known host, and StrictHostKeyChecking forbids adding it")]
    HostKeyRejected(String),

    #[error("{host} refused to authenticate {user} (tried: {tried})")]
    AuthenticationFailed {
        host: String,
        user: String,
        tried: String,
    },

    #[error("Cancelled")]
    Cancelled,

    #[error("Not connected to {0}")]
    NotConnected(String),

    #[error("The server did not answer in time")]
    Timeout,

    #[error("{0}")]
    Docker(String),

    #[error("Invalid container identifier")]
    InvalidContainerId,

    #[error("SSH error: {0}")]
    Ssh(#[from] russh::Error),

    #[error(transparent)]
    Io(#[from] io::Error),
}
