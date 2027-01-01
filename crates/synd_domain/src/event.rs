use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    FeedId, SubscriptionId, TimelineId, feed::FeedUrl, subscription::SubscriptionRequestId,
};

/// Feed changes and crawl progress published to subscribers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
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
    pub changed_at: Timestamp,
    /// Older journal events may have no IDs. Ignore those notifications.
    #[serde(default)]
    pub affected_timeline_ids: Vec<TimelineId>,
}

impl TimelineEntryChanged {
    pub fn new(changed_at: Timestamp, affected_timeline_ids: Vec<TimelineId>) -> Self {
        Self {
            changed_at,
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
    pub subscribed_at: Timestamp,
}

/// An established subscription ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsubscribed {
    pub subscription_id: SubscriptionId,
    pub feed_id: FeedId,
}
