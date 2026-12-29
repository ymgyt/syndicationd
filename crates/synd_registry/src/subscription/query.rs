use chrono::{DateTime, Utc};
use synd_feed::types::FeedUrl;

use crate::{
    FeedId,
    query::Page,
    subscription::{SubscriberId, Subscription},
};

/// Key for ordering a subscriber's established subscriptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriptionSortKey {
    SubscribedAt,
}

/// Position in subscription order, using the feed ID to break timestamp ties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubscriptionCursor {
    pub subscribed_at: DateTime<Utc>,
    pub feed_id: FeedId,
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
    pub after: Option<FeedUrl>,
    pub first: usize,
}

/// Page of current subscriptions returned by a subscription query.
pub type Subscriptions = Page<Subscription, FeedUrl>;

impl Subscriptions {
    pub fn from_subscriptions(
        subscriptions: Vec<Subscription>,
        has_next_page: bool,
        end_cursor: Option<FeedUrl>,
    ) -> Self {
        Self {
            nodes: subscriptions,
            has_next_page,
            end_cursor,
        }
    }
}
