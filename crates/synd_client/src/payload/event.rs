use domain::event::{CrawlJobQueued, Subscribed, Unsubscribed};
use jiff::Timestamp;
use serde::Deserialize;

/// Notifications received on the GraphQL feed event stream.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "__typename")]
pub enum Event {
    EventsReady,
    TimelineEntryChanged(TimelineEntryChanged),
    Subscribed(Subscribed),
    Unsubscribed(Unsubscribed),
    CrawlJobQueued(CrawlJobQueued),
}

#[derive(Debug, Clone, Deserialize)]
pub struct TimelineEntryChanged {
    pub changed_at: Timestamp,
    /// Older journal events do not identify the affected timelines.
    pub affected_timeline_ids: Option<Vec<super::TimelineId>>,
}
