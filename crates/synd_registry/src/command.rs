use domain::{
    SubscriptionId,
    feed::FeedUrl,
    labels::Labels,
    subscription::CrawlPolicy,
    timeline::{CelSrc, TimelineName},
};

use crate::{crawl::request::CrawlRequestId, subscription::SubscribeOutcome, timeline::TimelineId};

/// Name and membership rule for a new timeline.
#[derive(Debug, Clone)]
pub struct CreateTimelineCommand {
    pub name: TimelineName,
    pub filter_expression: CelSrc,
}

/// Identity of the timeline saved by the create command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateTimelineOutput {
    pub timeline_id: TimelineId,
}

/// Edits the supplied fields of a timeline.
#[derive(Debug, Clone)]
pub struct UpdateTimelineCommand {
    pub timeline_id: TimelineId,
    pub name: Option<TimelineName>,
    pub filter_expression: Option<CelSrc>,
}

pub(crate) struct DeleteTimelineCommand {
    pub(crate) timeline_id: TimelineId,
}

/// Requests a subscription or updates its settings.
#[derive(Debug, Clone)]
pub struct SubscribeCommand {
    pub feed_url: FeedUrl,
    pub labels: Labels,
    pub crawl_policy: Option<CrawlPolicy>,
}

/// Result returned after handling a subscribe request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscribeOutput {
    pub feed_url: FeedUrl,
    pub outcome: SubscribeOutcome,
}

/// Request to end an established subscription.
#[derive(Debug, Clone)]
pub struct UnsubscribeCommand {
    pub subscription_id: SubscriptionId,
}

/// Result returned after handling an unsubscribe request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsubscribeOutput {
    pub subscription_id: SubscriptionId,
}

/// Request to trigger one crawl outside the periodic schedule.
#[derive(Debug, Clone)]
pub struct RequestCrawlCommand {
    pub feed_url: FeedUrl,
}

/// Result returned after handling a crawl request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestCrawlOutput {
    pub request_id: CrawlRequestId,
}
