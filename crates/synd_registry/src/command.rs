use bon::Builder;
use domain::{
    SubscriptionId,
    feed::FeedUrl,
    labels::Labels,
    subscription::CrawlPolicy,
    timeline::{CelSrc, TimelineName},
};

use crate::{crawl::request::CrawlRequestId, subscription::SubscribeOutcome, timeline::TimelineId};

/// Name and membership rule for a new timeline.
#[derive(Debug, Builder, Clone)]
pub struct CreateTimelineCommand {
    pub(crate) name: TimelineName,
    pub(crate) filter_expression: CelSrc,
}

/// Identity of the timeline saved by the create command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateTimelineOutput {
    pub timeline_id: TimelineId,
}

/// Edits the supplied fields of a timeline.
#[derive(Debug, Builder, Clone)]
pub struct UpdateTimelineCommand {
    pub(crate) timeline_id: TimelineId,
    pub(crate) name: Option<TimelineName>,
    pub(crate) filter_expression: Option<CelSrc>,
}

/// Requests deletion of an existing timeline.
#[derive(Debug, Builder, Clone)]
pub struct DeleteTimelineCommand {
    pub(crate) timeline_id: TimelineId,
}

/// Requests a subscription or updates its settings.
#[derive(Debug, Builder, Clone)]
pub struct SubscribeCommand {
    pub(crate) feed_url: FeedUrl,
    pub(crate) labels: Labels,
    pub(crate) crawl_policy: Option<CrawlPolicy>,
}

/// Result returned after handling a subscribe request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscribeOutput {
    pub feed_url: FeedUrl,
    pub outcome: SubscribeOutcome,
}

/// Request to end an established subscription.
#[derive(Debug, Builder, Clone)]
pub struct UnsubscribeCommand {
    pub(crate) subscription_id: SubscriptionId,
}

/// Result returned after handling an unsubscribe request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsubscribeOutput {
    pub subscription_id: SubscriptionId,
}

/// Request to trigger one crawl outside the periodic schedule.
#[derive(Debug, Builder, Clone)]
pub struct RequestCrawlCommand {
    pub(crate) feed_url: FeedUrl,
}

/// Result returned after handling a crawl request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestCrawlOutput {
    pub request_id: CrawlRequestId,
}
