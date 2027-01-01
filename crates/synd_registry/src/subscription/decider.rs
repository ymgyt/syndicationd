use synd_domain::{SubscriptionId, feed::FeedUrl};
use thiserror::Error;

/// Domain rejection returned before any state mutation or journal append.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SubscriptionReject {
    #[error("subscription already exists or is pending with different attributes for {0}")]
    Conflict(FeedUrl),
    #[error("subscription not found: {0}")]
    NotSubscribed(SubscriptionId),
}
