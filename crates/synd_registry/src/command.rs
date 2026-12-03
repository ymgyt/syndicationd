use synd_feed::types::{FeedUrl, SubscriptionLabels, TimelineName};

use crate::{
    crawl::{policy::CrawlPolicy, request::RequestCrawlOutcome},
    subscription::{SubscribeOutcome, SubscriberId, SubscriptionKey, UnsubscribeOutcome},
    timeline::{CelText, TimelineId},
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

/// Request to create or update one subscriber/feed relation.
#[derive(Debug, Clone)]
pub struct SubscribeFeedCommand {
    pub subscriber_id: SubscriberId,
    pub feed_url: FeedUrl,
    pub labels: SubscriptionLabels,
    pub crawl_policy: Option<CrawlPolicy>,
}

/// Result returned after handling a subscribe request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscribeFeedOutput {
    pub outcome: SubscribeOutcome,
}

impl SubscribeFeedOutput {
    pub fn subscription(&self) -> &SubscriptionKey {
        match &self.outcome {
            SubscribeOutcome::Subscribed(subscription)
            | SubscribeOutcome::Changed(subscription)
            | SubscribeOutcome::Unchanged(subscription) => subscription,
        }
    }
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
    pub outcome: RequestCrawlOutcome,
}
