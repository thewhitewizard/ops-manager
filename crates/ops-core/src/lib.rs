//! Everything Ops Manager does, with no knowledge of the user interface.
//!
//! [`Workspace`] is the entry point: it owns the SSH configuration, one
//! connection per host, and the shells multiplexed on those connections. It also
//! opens shells of this computer, described by [`local`].
//! [`commands`] and [`routines`] hold what the user saved to run later,
//! [`broadcast`] runs a command on several hosts at once, [`checks`] asks
//! web services whether they are well, [`alerts`] tells what deserves a
//! notification, and
//! [`assistant`] talks to Claude about a host. [`tunnel`] brings remote ports to
//! this computer, [`database`] queries database servers, and [`transfer`] copies
//! files.

pub mod alerts;
pub mod assistant;
mod auth;
pub mod broadcast;
pub mod checks;
pub mod claude;
pub mod commands;
mod connection;
pub mod database;
pub mod disk;
pub mod docker;
mod error;
mod excerpt;
pub mod favorites;
pub mod files;
mod host_keys;
pub mod local;
pub mod project;
mod prompt;
mod route;
pub mod routines;
pub mod script;
pub mod sessions;
pub mod shell;
pub mod ssh_config;
mod store;
pub mod tmux;
pub mod transfer;
pub mod tunnel;
mod upload;
pub mod usage;
mod whereabouts;
mod workspace;

pub use error::{Error, Result};
pub use host_keys::HostKeyStore;
pub use prompt::{HostKeyQuestion, Prompter, SecretKind, SecretQuestion};
pub use workspace::{Attendance, Program, ShellId, Workspace};
