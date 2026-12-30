use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synd_domain::subscription::{Subscription, SubscriptionId};
use thiserror::Error;

use crate::query::{Page, Pagination};

/// Key for ordering established subscriptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SubscriptionSortKey {
    SubscribedAt,
}

/// Position in subscription order, using the subscription ID to break timestamp ties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionCursor {
    pub subscribed_at: Timestamp,
    pub subscription_id: SubscriptionId,
}

impl SubscriptionCursor {
    pub fn decode(value: &str) -> Result<Self, SubscriptionCursorError> {
        serde_json::from_str(value).map_err(SubscriptionCursorError::Invalid)
    }

    pub fn encode(&self) -> String {
        serde_json::to_string(self).expect("subscription cursor serialization should not fail")
    }
}

#[derive(Debug, Error)]
pub enum SubscriptionCursorError {
    #[error("invalid subscription cursor: {0}")]
    Invalid(serde_json::Error),
}

impl From<&Subscription> for SubscriptionCursor {
    fn from(subscription: &Subscription) -> Self {
        Self {
            subscribed_at: subscription.subscribed_at,
            subscription_id: subscription.id,
        }
    }
}

/// Query for current subscriptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SubscriptionsQuery {
    pub pagination: Pagination<SubscriptionSortKey, SubscriptionCursor>,
}

/// Page of current subscriptions returned by a subscription query.
pub type Subscriptions = Page<Subscription, SubscriptionCursor>;
