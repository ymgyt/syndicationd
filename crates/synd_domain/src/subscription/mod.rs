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
    pub attrs: SubscriptionAttrs,
    pub feed_id: FeedId,
}

define_uuid_id! {
    /// Identifies one subscription from establishment until cancellation.
    /// Resubscribing to the same feed creates a new identity.
    pub struct SubscriptionId;
}

define_uuid_id! {
    /// Identifies one request independently of the eventual feed and subscription.
    pub struct SubscriptionRequestId;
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

/// A positive whole number of seconds between polls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Duration", into = "Duration")]
pub struct PollingInterval(i64);

impl PollingInterval {
    pub fn seconds(self) -> i64 {
        self.0
    }
}

impl TryFrom<i64> for PollingInterval {
    type Error = InvalidPollingInterval;

    fn try_from(seconds: i64) -> Result<Self, Self::Error> {
        if seconds <= 0 {
            return Err(InvalidPollingInterval);
        }
        Ok(Self(seconds))
    }
}

impl TryFrom<Duration> for PollingInterval {
    type Error = InvalidPollingInterval;

    /// Discards fractional seconds before validating the interval.
    fn try_from(duration: Duration) -> Result<Self, Self::Error> {
        let seconds = i64::try_from(duration.as_secs()).map_err(|_| InvalidPollingInterval)?;
        Self::try_from(seconds)
    }
}

impl From<PollingInterval> for Duration {
    fn from(interval: PollingInterval) -> Self {
        Self::from_secs(interval.seconds().cast_unsigned())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("polling interval must be a positive whole number of seconds")]
pub struct InvalidPollingInterval;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::PollingInterval;

    #[test]
    fn polling_interval_requires_positive_whole_seconds() {
        assert!(PollingInterval::try_from(-1).is_err());
        assert!(PollingInterval::try_from(0).is_err());
        assert!(PollingInterval::try_from(Duration::from_millis(999)).is_err());
        assert!(
            PollingInterval::try_from(Duration::from_secs(i64::MAX.cast_unsigned() + 1)).is_err()
        );
        for seconds in [1, i64::MAX] {
            let interval = PollingInterval::try_from(seconds).unwrap();
            assert_eq!(Duration::from(interval).as_secs(), seconds.cast_unsigned());
        }
    }

    #[test]
    fn polling_interval_preserves_duration_json() {
        let json = r#"{"secs":3600,"nanos":0}"#;
        let interval: PollingInterval = serde_json::from_str(json).unwrap();
        assert_eq!(interval.seconds(), 3600);
        assert_eq!(serde_json::to_string(&interval).unwrap(), json);
        let fractional: PollingInterval =
            serde_json::from_str(r#"{"secs":1,"nanos":500000000}"#).unwrap();
        assert_eq!(fractional.seconds(), 1);
    }
}
