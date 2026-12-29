use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{FeedSubscriptionAttrs, SubscriptionKey};
use crate::event::SubscriptionRequestedEvent;

/// Identifies one request independently of the eventual feed and subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, derive_more::From)]
pub struct SubscriptionRequestId(Uuid);

impl SubscriptionRequestId {
    pub(crate) fn as_uuid(&self) -> Uuid {
        self.0
    }
}

/// A subscriber's pending request to follow a feed.
#[derive(Debug)]
pub(crate) struct SubscriptionRequest {
    pub id: SubscriptionRequestId,
    pub key: SubscriptionKey,
    pub attrs: FeedSubscriptionAttrs,
    pub requested_at: DateTime<Utc>,
}

/// Result of applying new terms to a pending request.
pub(super) enum SubscriptionRequestUpdate {
    Unchanged,
    Changed,
}

impl SubscriptionRequest {
    pub(super) fn create(
        key: SubscriptionKey,
        attrs: FeedSubscriptionAttrs,
        requested_at: DateTime<Utc>,
    ) -> (Self, SubscriptionRequestedEvent) {
        let id = SubscriptionRequestId(Uuid::now_v7());
        let request = Self {
            id,
            key,
            attrs,
            requested_at,
        };
        let event = SubscriptionRequestedEvent {
            request_id: id,
            subscription: request.key.clone(),
        };
        (request, event)
    }

    pub(super) fn update(&mut self, attrs: FeedSubscriptionAttrs) -> SubscriptionRequestUpdate {
        if self.attrs == attrs {
            return SubscriptionRequestUpdate::Unchanged;
        }
        self.attrs = attrs;
        SubscriptionRequestUpdate::Changed
    }
}
