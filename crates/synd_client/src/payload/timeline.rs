use bon::Builder;
use domain::{
    feed::{FeedUrl, entry::Body},
    subscription::{Subscription, SubscriptionAttrs, SubscriptionId},
    timeline::{CelSrc, TimelineName},
};
use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};

use super::{Connection, EntryId, Pagination, TimelineId};

#[derive(Debug, Serialize)]
pub struct CreateTimelineInput {
    pub name: TimelineName,
    pub filter_expression: CelSrc,
}

#[derive(Debug, Deserialize)]
pub struct CreateTimelineOutput {
    pub timeline_id: TimelineId,
}

/// Request one page of entries from a timeline.
#[derive(Debug, Builder, Serialize)]
pub struct TimelineEntriesRequest {
    timeline_id: TimelineId,
    #[builder(default)]
    #[serde(flatten)]
    pagination: Pagination,
    /// Include entries whose order time is at or after this instant.
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<Timestamp>,
    /// Include entries whose order time is before this instant.
    #[serde(skip_serializing_if = "Option::is_none")]
    until: Option<Timestamp>,
}

impl TimelineEntriesRequest {
    pub fn timeline_id(&self) -> TimelineId {
        self.timeline_id
    }

    pub(crate) fn has_time_range(&self) -> bool {
        self.since.is_some() || self.until.is_some()
    }
}

pub type TimelineEntryConnection = Connection<EntryPayload>;

/// Page of timeline changes for incremental sync, ordered by seq.
#[derive(Debug, Clone, Deserialize)]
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
    Upsert { entry: Box<EntryPayload<B>> },
    /// Remove the entry identified by `entry_id`
    #[serde(rename = "TimelineChangeRemove")]
    Remove { entry_id: EntryId },
}

/// A timeline entry with its source feed and the viewer's current subscription, if any.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct EntryPayload<B = Body> {
    pub entry: domain::Entry<B>,
    pub feed: domain::Feed,
    pub subscription: Option<Subscription>,
}

/// Reads the GraphQL response, where entry fields are at the root and the subscription
/// is nested under `feed`. This differs from the serialized payload.
impl<'de, B: Deserialize<'de>> Deserialize<'de> for EntryPayload<B> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Fields<B> {
            #[serde(flatten)]
            entry: domain::Entry<B>,
            feed: FeedFields,
        }

        #[derive(Deserialize)]
        struct FeedFields {
            #[serde(flatten)]
            feed: domain::Feed,
            subscription: Option<SubscriptionFields>,
        }

        #[derive(Deserialize)]
        struct SubscriptionFields {
            id: SubscriptionId,
            subscribed_at: Timestamp,
            #[serde(flatten)]
            attrs: SubscriptionAttrs,
        }

        let fields = Fields::deserialize(deserializer)?;
        let FeedFields { feed, subscription } = fields.feed;
        let subscription = subscription.map(|s| Subscription {
            id: s.id,
            subscribed_at: s.subscribed_at,
            attrs: s.attrs,
            feed_id: feed.id(),
        });
        Ok(Self {
            entry: fields.entry,
            feed,
            subscription,
        })
    }
}

/// Source feed of an entry.
#[derive(Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Feed {
    pub title: Option<String>,
    /// URL used to subscribe to the feed.
    pub url: FeedUrl,
}

impl From<domain::Feed> for Feed {
    fn from(feed: domain::Feed) -> Self {
        let (_, feed) = feed.into_parts();
        Self {
            title: feed.title.map(|title| title.as_str().to_owned()),
            url: feed.url,
        }
    }
}
