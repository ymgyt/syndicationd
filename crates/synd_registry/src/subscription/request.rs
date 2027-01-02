use domain::{
    FeedId, Subscription, SubscriptionId, event::Subscribed, feed::FeedUrl,
    subscription::SubscriptionAttrs,
};
use stdx::time::Time;

use super::SubscriptionRequestId;
use crate::journal::{InternalEvent, SubscriptionRequestedEvent};

/// A pending request to follow a feed.
#[derive(Debug)]
pub(crate) struct SubscriptionRequest {
    pub id: SubscriptionRequestId,
    pub feed_url: FeedUrl,
    pub attrs: SubscriptionAttrs,
    pub requested_at: Time,
}

impl SubscriptionRequest {
    pub(super) fn create(
        feed_url: FeedUrl,
        attrs: SubscriptionAttrs,
        requested_at: Time,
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
        subscribed_at: Time,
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
        };
        (subscription, InternalEvent::new(subscribed_at, event))
    }
}
