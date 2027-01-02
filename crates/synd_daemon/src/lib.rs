//! Client and server for the local daemon.
#![warn(rustdoc::broken_intra_doc_links)]

#[cfg(unix)]
mod claim;
pub mod client;
mod connection;
mod database;
mod error;
mod instance;
mod lock;
pub mod server;
mod session;
mod startup;

pub use ::api::session::{DaemonSessionConfig, DaemonSessionLeasePolicy};
pub use client::{Client, LaunchInfo, ShutdownResult, State, Status};
pub use database::Database;
pub use error::{Error, Result};
pub use instance::{Instance, InstanceId};
pub use protocol::CapabilitySet;
pub use protocol::daemon::{DaemonIdleShutdownStatus, DaemonSessionStatus};
pub use server::Server;
pub use session::Session;
