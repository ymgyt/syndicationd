use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    FeedId, SubscriptionId, TimelineId, feed::FeedUrl, subscription::SubscriptionRequestId,
};

/// Feed changes and crawl progress published to subscribers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub occurred_at: Timestamp,
    pub kind: EventKind,
}

/// The fact reported by an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum EventKind {
    TimelineEntryChanged(TimelineEntryChanged),
    Subscribed(Subscribed),
    Unsubscribed(Unsubscribed),
    CrawlJobQueued(CrawlJobQueued),
}

/// A crawl job was queued for this feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlJobQueued {
    pub feed_url: FeedUrl,
}

/// The visible contents of a timeline changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineEntryChanged {
    /// Ignore notifications with an empty list of IDs.
    pub affected_timeline_ids: Vec<TimelineId>,
}

impl TimelineEntryChanged {
    pub fn new(affected_timeline_ids: Vec<TimelineId>) -> Self {
        Self {
            affected_timeline_ids,
        }
    }
}

/// A subscription request was fulfilled for a feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscribed {
    pub subscription_id: SubscriptionId,
    pub feed_id: FeedId,
    pub request_id: SubscriptionRequestId,
}

/// An established subscription ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsubscribed {
    pub subscription_id: SubscriptionId,
    pub feed_id: FeedId,
}
