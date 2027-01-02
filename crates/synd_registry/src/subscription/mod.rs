//! Subscription identities and current relation state.

use std::fmt;

use serde::{Deserialize, Serialize};

pub mod decider;
mod handler;
mod projection;
pub mod query;
mod request;

pub use decider::SubscriptionReject;
pub use domain::subscription::{SubscribeOutcome, SubscriptionRequestId};
pub(crate) use handler::SubscriptionHandler;
pub(crate) use projection::SubscriptionProj;
pub(crate) use request::SubscriptionRequest;

/// Identifies a subscriber in the registry.
///
/// API and UI layers decide how authenticated principals map to this value.
/// The registry does not model local users or authentication providers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SubscriberId(String);

impl SubscriberId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SubscriberId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&SubscriptionRequest> for SubscribeOutcome {
    fn from(request: &SubscriptionRequest) -> Self {
        Self::Requested {
            request_id: request.id,
            requested_at: request.requested_at,
        }
    }
}
