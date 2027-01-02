use bon::Builder;
use domain::{
    feed::entry::{Body, Excerpt, ExcerptGenerator},
    subscription::{Subscription, SubscriptionAttrs, SubscriptionId},
    timeline::{CelSrc, TimelineName},
};
use serde::{Deserialize, Deserializer, Serialize};
use stdx::time::Time;

use super::{Connection, EntryId, Pagination, TimelineId};

/// Name and filter expression for a new timeline.
#[derive(Debug, Builder, Serialize)]
pub struct CreateTimelineInput {
    name: TimelineName,
    filter_expression: CelSrc,
}

impl CreateTimelineInput {
    pub fn name(&self) -> &TimelineName {
        &self.name
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateTimelineOutput {
    pub timeline_id: TimelineId,
}

/// Request one page of entries from a timeline.
#[derive(Debug, Builder, Deserialize, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct ListTimelineEntriesInput {
    /// ID returned by `list_timelines`.
    timeline_id: TimelineId,
    #[builder(default)]
    #[serde(flatten)]
    pagination: Pagination,
    /// Include entries with `entry.order_time` at or after this RFC 3339 timestamp.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "jsonschema", schemars(with = "Option<String>", extend("format" = "date-time")))]
    since: Option<Time>,
    /// Include entries with `entry.order_time` before this RFC 3339 timestamp.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "jsonschema", schemars(with = "Option<String>", extend("format" = "date-time")))]
    until: Option<Time>,
}

impl ListTimelineEntriesInput {
    pub fn timeline_id(&self) -> TimelineId {
        self.timeline_id
    }

    pub(crate) fn has_time_range(&self) -> bool {
        self.since.is_some() || self.until.is_some()
    }
}

pub type ListTimelineEntriesOutput = Connection<EntryPayload>;

/// Page of timeline entry changes for incremental sync, ordered by seq.
#[derive(Debug, Clone, Deserialize)]
pub struct ListTimelineEntryChangesOutput {
    pub changes: Vec<TimelineEntryChange>,
    /// Seq the client remembers after applying this page
    pub seq: i64,
    pub has_more: bool,
}

/// One timeline entry change, applied in seq order.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "__typename")]
pub enum TimelineEntryChange<B = Body> {
    /// Insert or overwrite the entry at its `(order_time, entry.id)` position
    #[serde(rename = "TimelineEntryChangeUpsert")]
    Upsert { entry: Box<EntryPayload<B>> },
    /// Remove the entry identified by `entry_id`
    #[serde(rename = "TimelineEntryChangeRemove")]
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

impl EntryPayload {
    /// Replaces the entry body with an excerpt, preserving its feed and subscription.
    pub fn map_excerpt(self, generator: &impl ExcerptGenerator) -> EntryPayload<Excerpt> {
        EntryPayload {
            entry: self.entry.map_excerpt(generator),
            feed: self.feed,
            subscription: self.subscription,
        }
    }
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
            subscribed_at: Time,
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
