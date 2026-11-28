use synd_feed::types::FeedUrl;

use crate::subscription::{SubscriberId, Subscription};

/// Query for one subscriber's current subscriptions.
#[derive(Debug, Clone)]
pub struct SubscriptionsQuery {
    pub subscriber_id: SubscriberId,
    pub after: Option<FeedUrl>,
    pub first: usize,
}

/// Page of current subscriptions returned by a subscription query.
#[derive(Debug, Clone)]
pub struct Subscriptions {
    pub subscriptions: Vec<Subscription>,
    pub has_next_page: bool,
    pub end_cursor: Option<FeedUrl>,
}

pub(crate) trait SubscriptionIteratorExt<E> {
    fn collect_page(self, first: usize) -> Result<Subscriptions, E>;
}

impl<I, E> SubscriptionIteratorExt<E> for I
where
    I: ExactSizeIterator<Item = Result<Subscription, E>>,
{
    fn collect_page(self, first: usize) -> Result<Subscriptions, E> {
        let has_next_page = self.len() > first;
        let subscriptions = self.take(first).collect::<Result<_, _>>()?;
        Ok(Subscriptions::new(subscriptions, has_next_page))
    }
}

impl Subscriptions {
    pub(crate) fn new(subscriptions: Vec<Subscription>, has_next_page: bool) -> Self {
        let end_cursor = subscriptions.last().map(|sub| sub.feed_url.clone());
        Self::from_subscriptions(subscriptions, has_next_page, end_cursor)
    }

    pub fn from_subscriptions(
        subscriptions: Vec<Subscription>,
        has_next_page: bool,
        end_cursor: Option<FeedUrl>,
    ) -> Self {
        Self {
            subscriptions,
            has_next_page,
            end_cursor,
        }
    }
}
