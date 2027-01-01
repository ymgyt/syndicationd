use jiff::Timestamp;
use synd_domain::{
    FeedId, Subscription, SubscriptionId, feed::FeedUrl, subscription::SubscriptionAttrs,
};

use super::SubscriptionRequestId;
use crate::journal::{SubscribedEvent, SubscriptionRequestedEvent};

/// A pending request to follow a feed.
#[derive(Debug)]
pub(crate) struct SubscriptionRequest {
    pub id: SubscriptionRequestId,
    pub feed_url: FeedUrl,
    pub attrs: SubscriptionAttrs,
    pub requested_at: Timestamp,
}

impl SubscriptionRequest {
    pub(super) fn create(
        feed_url: FeedUrl,
        attrs: SubscriptionAttrs,
        requested_at: Timestamp,
    ) -> (Self, SubscriptionRequestedEvent) {
        let id = SubscriptionRequestId::generate();
        let request = Self {
            id,
            feed_url,
            attrs,
            requested_at,
        };
        let event = SubscriptionRequestedEvent { request_id: id };
        (request, event)
    }

    pub(super) fn fulfill(
        self,
        feed_id: FeedId,
        subscribed_at: Timestamp,
    ) -> (Subscription, SubscribedEvent) {
        let subscription = Subscription {
            id: SubscriptionId::generate(),
            feed_id,
            attrs: self.attrs,
            subscribed_at,
        };
        let event = SubscribedEvent {
            request_id: self.id,
            feed_url: self.feed_url,
            subscription_id: subscription.id,
            feed_id,
            subscribed_at,
        };
        (subscription, event)
    }
}
