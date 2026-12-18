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

    #[error("{0}")]
    Tmux(String),

    #[error(
        "Claude Code is not installed on this host. Install it there with: \
         curl -fsSL https://claude.ai/install.sh | bash"
    )]
    ClaudeMissing,

    #[error(
        "Claude Code is not installed on this computer. See https://claude.com/claude-code, then \
         run it once to log in."
    )]
    LocalClaudeMissing,

    #[error("{0}")]
    Assistant(String),

    #[error("{0}")]
    Project(String),

    #[error("The disks could not be read: {0}")]
    Disk(String),

    #[error("{0}")]
    Sessions(String),

    #[error("{0}")]
    File(String),

    #[error("{0}")]
    Tunnel(String),

    /// The host passes nothing on, whatever the address.
    #[error("This server does not allow tunnels (AllowTcpForwarding in its sshd_config)")]
    TunnelsForbidden,

    #[error("{0}")]
    Check(String),

    #[error("{0}")]
    Database(String),

    /// The database server wants a password, or another one.
    #[error("{0}")]
    DatabaseLogin(String),

    #[error("The shell could not start: {0}")]
    LocalShell(String),

    #[error("Invalid container identifier")]
    InvalidContainerId,

    #[error("Invalid image name")]
    InvalidImageReference,

    #[error("Add {0} first")]
    Missing(&'static str),

    #[error("A routine has to run {0}")]
    InvalidSchedule(&'static str),

    #[error("This routine does not exist any more")]
    UnknownRoutine,

    #[error(
        "{0} needs your answer to connect. Run the routine yourself once, keep a shell open on \
         this host, or load your key in the SSH agent."
    )]
    Unattended(String),

    #[error("The connection was lost before the end")]
    Interrupted,

    #[error("Stopped after running for too long")]
    TooLong,

    #[error("Cannot use {file}: {reason}")]
    Storage { file: String, reason: String },

    #[error("SSH error: {0}")]
    Ssh(#[from] russh::Error),

    #[error(transparent)]
    Io(#[from] io::Error),
}

impl Error {
    /// Whether trying again is pointless until the user does something.
    pub(crate) fn needs_user(&self) -> bool {
        matches!(
            self,
            Self::AuthenticationFailed { .. }
                | Self::HostKeyChanged { .. }
                | Self::HostKeyRejected(_)
                | Self::Unattended(_)
                | Self::UnknownHost(_)
                | Self::UnsupportedOption { .. }
        )
    }
}
