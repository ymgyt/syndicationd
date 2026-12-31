use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synd_domain::{
    FeedId, Subscription, SubscriptionId, feed::FeedUrl, subscription::SubscriptionAttrs,
};
use uuid::Uuid;

use crate::journal::{SubscribedEvent, SubscriptionRequestedEvent};

/// Identifies one request independently of the eventual feed and subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, derive_more::From)]
pub struct SubscriptionRequestId(Uuid);

impl SubscriptionRequestId {
    pub(crate) fn as_uuid(&self) -> Uuid {
        self.0
    }
}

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
        let id = SubscriptionRequestId(Uuid::now_v7());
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
            feed_url: self.feed_url,
            subscription_id: subscription.id,
            feed_id,
            subscribed_at,
        };
        (subscription, event)
    }
}
