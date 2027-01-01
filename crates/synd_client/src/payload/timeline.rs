use bon::Builder;
use domain::{
    feed::{FeedUrl, entry::Body},
    timeline::{CelSrc, TimelineName},
};
use feed::types::{SubscriptionLabels, Time};
use serde::{Deserialize, Serialize};

use super::{Connection, EntryId, Pagination};

pub use uuid::Uuid as TimelineId;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    pub id: TimelineId,
    pub name: TimelineName,
    pub last_seq: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTimelineInput {
    pub name: TimelineName,
    pub filter_expression: CelSrc,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTimelinePayload {
    pub timeline_id: TimelineId,
}

/// Request one page of entries from a timeline.
#[derive(Debug, Builder, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEntriesRequest {
    timeline_id: TimelineId,
    #[builder(default)]
    #[serde(flatten)]
    pagination: Pagination,
    /// Include entries whose order time is at or after this instant.
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<Time>,
    /// Include entries whose order time is before this instant.
    #[serde(skip_serializing_if = "Option::is_none")]
    until: Option<Time>,
}

impl TimelineEntriesRequest {
    pub fn timeline_id(&self) -> TimelineId {
        self.timeline_id
    }

    pub(crate) fn has_time_range(&self) -> bool {
        self.since.is_some() || self.until.is_some()
    }
}

pub type TimelineEntryConnection = Connection<Entry>;

/// Page of timeline changes for incremental sync, ordered by seq.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineChangesPayload {
    pub changes: Vec<TimelineChange>,
    /// Seq the client remembers after applying this page
    pub seq: i64,
    pub has_more: bool,
}

/// One timeline change, applied in seq order.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "__typename")]
pub enum TimelineChange<B = Body> {
    /// Insert or overwrite the entry at its `(order_time, entry.id)` position
    #[serde(rename = "TimelineChangeUpsert")]
    Upsert { entry: Box<Entry<B>> },
    /// Remove the entry identified by `entry_id`
    #[serde(rename = "TimelineChangeRemove", rename_all = "camelCase")]
    Remove { entry_id: EntryId },
}

/// An article with the feed context selected by the timeline query.
#[derive(Debug, Clone, Deserialize)]
pub struct Entry<B = Body> {
    #[serde(flatten)]
    pub article: domain::Entry<B>,
    pub feed: FeedMeta,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FeedMeta {
    pub title: Option<String>,
    pub url: FeedUrl,
    pub subscription: Option<SubscriptionMeta>,
}

/// Subscription details included with an entry’s feed.
#[derive(Debug, Clone, Deserialize)]
pub struct SubscriptionMeta {
    pub labels: SubscriptionLabels,
}

/// Source feed of an entry.
#[derive(Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Feed {
    pub title: Option<String>,
    /// URL used to subscribe to the feed.
    pub url: FeedUrl,
}

impl From<FeedMeta> for Feed {
    fn from(feed: FeedMeta) -> Self {
        Self {
            title: feed.title,
            url: feed.url,
        }
    }
}
