//! syndicationd graphql api server crate
#![allow(clippy::new_without_default)]
#![warn(rustdoc::broken_intra_doc_links)]

pub mod client;
pub mod config;
pub mod dependency;
mod error;
pub(crate) mod gql;
pub mod monitor;
pub(crate) mod principal;
pub mod serve;
pub mod session;
pub mod shutdown;

pub use error::{Error, Result};

/// Exposes the API schema for local documentation without running application resolvers.
#[cfg(feature = "introspection")]
pub fn introspection_schema() -> impl async_graphql::Executor {
    gql::schema_builder().introspection_only().finish()
}
