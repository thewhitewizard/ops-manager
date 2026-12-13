//! Everything Ops Manager does over SSH, with no knowledge of the user interface.
//!
//! [`Workspace`] is the entry point: it owns the SSH configuration, one
//! connection per host, and the shells multiplexed on those connections.

mod auth;
mod connection;
pub mod docker;
mod error;
mod host_keys;
mod prompt;
pub mod shell;
pub mod ssh_config;
mod workspace;

pub use error::{Error, Result};
pub use host_keys::HostKeyStore;
pub use prompt::{HostKeyQuestion, Prompter, SecretKind, SecretQuestion};
pub use workspace::{Program, ShellId, Workspace};
