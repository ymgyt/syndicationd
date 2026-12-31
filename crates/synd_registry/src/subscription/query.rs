use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synd_domain::subscription::{Subscription, SubscriptionId};

use crate::query::{Connection, Query};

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

impl From<&Subscription> for SubscriptionCursor {
    fn from(subscription: &Subscription) -> Self {
        Self {
            subscribed_at: subscription.subscribed_at,
            subscription_id: subscription.id,
        }
    }
}

/// Query for current subscriptions.
pub type SubscriptionsQuery = Query<SubscriptionSortKey, SubscriptionCursor>;

/// Page of current subscriptions returned by a subscription query.
pub type Subscriptions = Connection<Subscription>;
