use domain::event::{CrawlJobQueued, Subscribed, TimelineEntryChanged, Unsubscribed};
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
