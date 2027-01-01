//! Subscription identities and current relation state.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synd_domain::feed::FeedUrl;

pub mod decider;
mod handler;
mod projection;
pub mod query;
mod request;

pub use decider::SubscriptionReject;
pub(crate) use handler::SubscriptionHandler;
pub(crate) use projection::SubscriptionProj;
pub(crate) use request::SubscriptionRequest;
pub use synd_domain::subscription::SubscriptionRequestId;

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

/// Stable identity of one subscriber/feed relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionKey {
    pub subscriber_id: SubscriberId,
    pub feed_url: FeedUrl,
}

impl SubscriptionKey {
    pub fn new(subscriber_id: SubscriberId, feed_url: FeedUrl) -> Self {
        Self {
            subscriber_id,
            feed_url,
        }
    }
}

/// Result of applying a subscribe operation to current subscription state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscribeOutcome {
    Requested {
        request_id: SubscriptionRequestId,
        requested_at: Timestamp,
    },
    Unchanged,
}

impl From<&SubscriptionRequest> for SubscribeOutcome {
    fn from(request: &SubscriptionRequest) -> Self {
        Self::Requested {
            request_id: request.id,
            requested_at: request.requested_at,
        }
    }
}

/// Result of applying an unsubscribe operation to current subscription state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnsubscribeOutcome {
    Unsubscribed(SubscriptionKey),
}
