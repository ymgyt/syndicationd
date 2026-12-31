use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{feed::FeedId, labels::Labels, macros::define_uuid_id};

/// An established subscription to a registered feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub id: SubscriptionId,
    pub subscribed_at: Timestamp,
    pub labels: Labels,
    pub crawl_policy: CrawlPolicy,
    pub feed_id: FeedId,
}

define_uuid_id! {
    /// Identifies one subscription from establishment until cancellation.
    /// Resubscribing to the same feed creates a new identity.
    pub struct SubscriptionId;
}

/// Attributes supplied when requesting or updating a subscription.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionAttrs {
    pub labels: Labels,
    pub crawl_policy: CrawlPolicy,
}

/// Crawl settings for a subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlPolicy {
    pub polling: PollingPolicy,
}

/// How often the subscribed feed is polled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PollingPolicy {
    Never,
    Every(PollingInterval),
}

/// A nonzero duration between polls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Duration")]
pub struct PollingInterval(Duration);

impl PollingInterval {
    pub fn duration(self) -> Duration {
        self.0
    }
}

impl TryFrom<Duration> for PollingInterval {
    type Error = InvalidPollingInterval;

    fn try_from(duration: Duration) -> Result<Self, Self::Error> {
        if duration.is_zero() {
            return Err(InvalidPollingInterval);
        }
        Ok(Self(duration))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("polling interval must be greater than zero")]
pub struct InvalidPollingInterval;
