use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{TimelineId, feed::FeedUrl};

/// A crawl job was queued for this feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlJobQueued {
    pub feed_url: FeedUrl,
}

/// The visible contents of a timeline changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineChanged {
    pub changed_at: Timestamp,
    #[serde(default)]
    pub affected_timeline_ids: Vec<TimelineId>,
}

impl TimelineChanged {
    pub fn new(changed_at: Timestamp, affected_timeline_ids: Vec<TimelineId>) -> Self {
        Self {
            changed_at,
            affected_timeline_ids,
        }
    }
}
