use synd_feed::types::FeedUrl;

use crate::{
    query::Page,
    subscription::{SubscriberId, Subscription},
};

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
