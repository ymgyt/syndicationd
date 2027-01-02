//! Client and server for the local daemon.
#![warn(rustdoc::broken_intra_doc_links)]

mod api;
#[cfg(unix)]
mod claim;
pub mod client;
mod connection;
mod database;
mod error;
#[allow(dead_code)]
mod instance;
mod placement;
pub mod server;
mod session;
#[allow(dead_code)]
mod startup;
#[allow(dead_code)]
mod uds;

pub use ::api::session::{DaemonSessionConfig, DaemonSessionLeasePolicy};
pub use client::{Client, LaunchInfo, PlacementSummary, ShutdownResult, State, Status};
pub use database::Database;
pub use error::{Error, Result};
pub use protocol::CapabilitySet;
pub use protocol::daemon::{DaemonIdleShutdownStatus, DaemonSessionStatus};
pub use server::Server;
pub use session::{Handle as SessionHandle, Session};
