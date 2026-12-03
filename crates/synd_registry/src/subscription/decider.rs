use thiserror::Error;

use super::SubscriptionKey;

/// Domain rejection returned before any state mutation or journal append.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SubReject {
    #[error("feed is not subscribed: {0:?}")]
    NotSubscribed(SubscriptionKey),
}
