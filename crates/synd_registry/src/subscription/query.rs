use bon::Builder;
use domain::feed::FeedUrl;
use domain::subscription::{Subscription, SubscriptionId};
use serde::{Deserialize, Serialize};
use stdx::time::Time;

use crate::query::{Query, Sort, SortDirection};

/// Key for ordering established subscriptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SubscriptionSortKey {
    SubscribedAt,
}

impl SubscriptionSortKey {
    /// Orders subscriptions by this key in ascending order.
    pub fn asc(self) -> Sort<Self> {
        Sort::new(self, SortDirection::Asc)
    }

    /// Orders subscriptions by this key in descending order.
    pub fn desc(self) -> Sort<Self> {
        Sort::new(self, SortDirection::Desc)
    }
}

/// Position in subscription order, using the subscription ID to break timestamp ties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionCursor {
    pub subscribed_at: Time,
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

/// Conditions applied before paginating current subscriptions.
#[derive(Debug, Builder, Default, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct SubscriptionsCondition {
    /// Match any supplied URL. None includes all feeds, while an empty list matches none.
    pub(crate) feed_urls: Option<Vec<FeedUrl>>,
}

/// Query for current subscriptions.
pub type SubscriptionsQuery =
    Query<SubscriptionSortKey, SubscriptionCursor, SubscriptionsCondition>;
