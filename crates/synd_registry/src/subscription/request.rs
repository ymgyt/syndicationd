use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synd_domain::{feed::FeedUrl, subscription::SubscriptionAttrs};
use uuid::Uuid;

use crate::event::SubscriptionRequestedEvent;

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

/// Result of applying new terms to a pending request.
pub(super) enum SubscriptionRequestUpdate {
    Unchanged,
    Changed,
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
        let event = SubscriptionRequestedEvent {
            request_id: id,
            feed_url: request.feed_url.clone(),
        };
        (request, event)
    }

    pub(super) fn update(&mut self, attrs: SubscriptionAttrs) -> SubscriptionRequestUpdate {
        if self.attrs == attrs {
            return SubscriptionRequestUpdate::Unchanged;
        }
        self.attrs = attrs;
        SubscriptionRequestUpdate::Changed
    }
}
