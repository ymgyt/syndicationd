//! Error details shared by GraphQL resolvers and clients.

use serde::{Deserialize, Serialize};

/// Machine-readable fields in a GraphQL error's `extensions` object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorExtensions {
    pub code: ErrorCode,
    /// Whether the underlying failure may be temporary.
    /// Retrying a mutation also requires that it is safe to repeat.
    pub retryable: bool,
}

/// Identifies an application error independently of its display message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    InvalidInput,
    NotSubscribed,
    SubscriptionConflict,
    TimelineNameAlreadyExists,
    TimelineNotFound,
    Internal,
}
