use synd_domain::{
    feed,
    labels::Labels,
    subscription::CrawlPolicy,
    timeline::{CelText, TimelineName},
};
use synd_feed::types::FeedUrl;

use crate::{
    crawl::request::CrawlRequestId,
    subscription::{SubscribeOutcome, SubscriberId, SubscriptionKey, UnsubscribeOutcome},
    timeline::TimelineId,
};

pub use crate::timeline::CreateParams as CreateTimelineCommand;

/// Identity of the timeline saved by the create command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateTimelineOutput {
    pub timeline_id: TimelineId,
}

/// Edits the supplied fields of a subscriber's timeline.
#[derive(Debug, Clone)]
pub struct UpdateTimelineCommand {
    pub timeline_id: TimelineId,
    pub name: Option<TimelineName>,
    pub filter_expression: Option<CelText>,
}

pub(crate) struct DeleteTimelineCommand {
    pub(crate) timeline_id: TimelineId,
}

/// Requests a subscription or updates its settings.
#[derive(Debug, Clone)]
pub struct SubscribeFeedCommand {
    pub feed_url: feed::FeedUrl,
    pub labels: Labels,
    pub crawl_policy: Option<CrawlPolicy>,
}

/// Result returned after handling a subscribe request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscribeFeedOutput {
    pub feed_url: feed::FeedUrl,
    pub outcome: SubscribeOutcome,
}

/// Request to end one subscriber/feed relation.
#[derive(Debug, Clone)]
pub struct UnsubscribeFeedCommand {
    pub subscriber_id: SubscriberId,
    pub feed_url: FeedUrl,
}

/// Result returned after handling an unsubscribe request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsubscribeFeedOutput {
    pub outcome: UnsubscribeOutcome,
}

impl UnsubscribeFeedOutput {
    pub fn subscription(&self) -> &SubscriptionKey {
        match &self.outcome {
            UnsubscribeOutcome::Unsubscribed(subscription) => subscription,
        }
    }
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
