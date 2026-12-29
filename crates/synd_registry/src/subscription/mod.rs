//! Subscription identities and current relation state.

use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use synd_feed::types::{FeedUrl, SubscriptionLabels};

use crate::{crawl::policy::CrawlPolicy, event::FeedUnsubscribedEvent};

mod create;
pub mod decider;
mod handler;
mod projection;
pub mod query;
mod request;
mod update;

pub use decider::SubReject;
pub(crate) use handler::SubHandler;
pub(crate) use projection::SubscriptionProj;
pub(crate) use request::SubscriptionRequest;
pub use request::SubscriptionRequestId;

/// Identifies a subscriber in the registry.
///
/// API and UI layers decide how authenticated principals map to this value.
/// The registry does not model local users or authentication providers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[sqlx(transparent)]
pub struct SubscriberId(String);

impl SubscriberId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SubscriberId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Stable identity of one subscriber/feed relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionKey {
    pub subscriber_id: SubscriberId,
    pub feed_url: FeedUrl,
}

impl SubscriptionKey {
    pub fn new(subscriber_id: SubscriberId, feed_url: FeedUrl) -> Self {
        Self {
            subscriber_id,
            feed_url,
        }
    }
}

/// Registry-owned attributes applied to one subscriber/feed relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedSubscriptionAttrs {
    pub labels: SubscriptionLabels,
    pub crawl_policy: CrawlPolicy,
}

/// Result of applying a subscribe operation to current subscription state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscribeOutcome {
    Requested(SubscriptionKey),
    Changed(SubscriptionKey),
    Unchanged(SubscriptionKey),
}

/// Result of applying an unsubscribe operation to current subscription state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnsubscribeOutcome {
    Unsubscribed(SubscriptionKey),
}

/// Current subscription attributes for one subscriber/feed relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    pub subscriber_id: SubscriberId,
    pub feed_url: FeedUrl,
    pub labels: SubscriptionLabels,
    pub crawl_policy: CrawlPolicy,
    /// When the relation was created. Editing attributes keeps this value.
    pub subscribed_at: DateTime<Utc>,
}

impl Subscription {
    fn key(&self) -> SubscriptionKey {
        SubscriptionKey::new(self.subscriber_id.clone(), self.feed_url.clone())
    }

    fn attrs(&self) -> FeedSubscriptionAttrs {
        FeedSubscriptionAttrs {
            labels: self.labels.clone(),
            crawl_policy: self.crawl_policy,
        }
    }

    fn unsubscribe(self) -> FeedUnsubscribedEvent {
        FeedUnsubscribedEvent::new(SubscriptionKey::new(self.subscriber_id, self.feed_url))
    }
}
