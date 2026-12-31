use synd_domain::feed::FeedUrl;
use thiserror::Error;

use super::SubscriptionKey;

/// Domain rejection returned before any state mutation or journal append.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SubscriptionReject {
    #[error("subscription already exists or is pending with different attributes for {0}")]
    Conflict(FeedUrl),
    #[error("feed is not subscribed: {0:?}")]
    NotSubscribed(SubscriptionKey),
}
