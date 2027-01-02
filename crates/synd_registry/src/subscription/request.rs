use domain::{
    FeedId, Subscription, SubscriptionId, event::Subscribed, feed::FeedUrl,
    subscription::SubscriptionAttrs,
};
use jiff::Timestamp;

use super::SubscriptionRequestId;
use crate::journal::{InternalEvent, SubscriptionRequestedEvent};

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
    ) -> (Self, InternalEvent) {
        let id = SubscriptionRequestId::generate();
        let request = Self {
            id,
            feed_url,
            attrs,
            requested_at,
        };
        let event = SubscriptionRequestedEvent { request_id: id };
        (request, InternalEvent::new(requested_at, event))
    }

    pub(super) fn fulfill(
        self,
        feed_id: FeedId,
        subscribed_at: Timestamp,
    ) -> (Subscription, InternalEvent) {
        let subscription = Subscription {
            id: SubscriptionId::generate(),
            feed_id,
            attrs: self.attrs,
            subscribed_at,
        };
        let event = Subscribed {
            request_id: self.id,
            subscription_id: subscription.id,
            feed_id,
            subscribed_at,
        };
        (subscription, InternalEvent::new(subscribed_at, event))
    }
}
