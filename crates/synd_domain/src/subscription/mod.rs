use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{feed::FeedId, labels::Labels, macros::define_uuid_id};

/// An established subscription to a registered feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Subscription {
    pub id: SubscriptionId,
    #[cfg_attr(feature = "jsonschema", schemars(with = "String", extend("format" = "date-time")))]
    pub subscribed_at: Timestamp,
    #[serde(flatten)]
    pub attrs: SubscriptionAttrs,
    pub feed_id: FeedId,
}

define_uuid_id! {
    /// Identifies one subscription from establishment until cancellation.
    /// Resubscribing to the same feed creates a new identity.
    #[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
    pub struct SubscriptionId;
}

define_uuid_id! {
    /// Identifies one request independently of the eventual feed and subscription.
    pub struct SubscriptionRequestId;
}

/// Result of requesting a subscription.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SubscribeOutcome {
    Requested {
        #[cfg_attr(feature = "jsonschema", schemars(with = "String", extend("format" = "uuid")))]
        request_id: SubscriptionRequestId,
        #[cfg_attr(feature = "jsonschema", schemars(with = "String", extend("format" = "date-time")))]
        requested_at: Timestamp,
    },
    Unchanged,
}

/// Attributes supplied when requesting or updating a subscription.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct SubscriptionAttrs {
    pub labels: Labels,
    pub crawl_policy: CrawlPolicy,
}

/// Crawl settings for a subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CrawlPolicy {
    pub polling: PollingPolicy,
}

impl CrawlPolicy {
    pub fn new(polling: PollingPolicy) -> Self {
        Self { polling }
    }
}

/// How often the subscribed feed is polled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", content = "interval", deny_unknown_fields)]
pub enum PollingPolicy {
    Never,
    Every(Duration),
}
