use jiff::Timestamp;

use super::{Subscription, SubscriptionRequest};
use crate::{FeedId, event::SubscribedEvent};

impl Subscription {
    pub(super) fn create(
        request: SubscriptionRequest,
        feed_id: FeedId,
        subscribed_at: Timestamp,
    ) -> (Self, SubscribedEvent) {
        let subscription = Self {
            subscriber_id: request.key.subscriber_id,
            feed_id,
            feed_url: request.key.feed_url,
            labels: request.attrs.labels,
            crawl_policy: request.attrs.crawl_policy,
            subscribed_at,
        };
        let event = SubscribedEvent::new(
            subscription.feed_id,
            subscription.key(),
            subscription.attrs(),
            subscribed_at,
        );
        (subscription, event)
    }
}
