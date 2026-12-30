use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    FeedId,
    query::{Page, Pagination},
    subscription::{SubscriberId, Subscription},
};

/// Key for ordering a subscriber's established subscriptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SubscriptionSortKey {
    SubscribedAt,
}

/// Position in subscription order, using the feed ID to break timestamp ties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionCursor {
    pub subscribed_at: DateTime<Utc>,
    pub feed_id: FeedId,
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
            feed_id: subscription.feed_id,
        }
    }
}

/// Query for one subscriber's current subscriptions.
#[derive(Debug, Clone)]
pub struct SubscriptionsQuery {
    pub subscriber_id: SubscriberId,
    pub pagination: Pagination<SubscriptionSortKey, SubscriptionCursor>,
}

/// Page of current subscriptions returned by a subscription query.
pub type Subscriptions = Page<Subscription, SubscriptionCursor>;
