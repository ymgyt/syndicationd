use domain::{
    Timeline,
    feed::entry::{Entry, EntryId},
    timeline::TimelineName,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    query::{Connection, Query},
    timeline::TimelineId,
};

/// Key for ordering active timelines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TimelineSortKey {
    Name,
}

/// Position in name order, with timeline ID breaking ties.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineCursor {
    pub name: TimelineName,
    pub timeline_id: TimelineId,
}

impl From<&Timeline> for TimelineCursor {
    fn from(timeline: &Timeline) -> Self {
        Self {
            name: timeline.attrs().name.clone(),
            timeline_id: timeline.id(),
        }
    }
}

pub type TimelinesQuery = Query<TimelineSortKey, TimelineCursor>;
pub type Timelines = Connection<Timeline>;

/// Key for ordering entries, with entry ID breaking ties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntrySortKey {
    OrderTime,
}

/// Query for the current entries in a timeline.
pub type TimelineEntriesQuery = Query<EntrySortKey, EntryCursor, TimelineEntriesCondition>;

/// Timeline and optional time range to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimelineEntriesCondition {
    pub timeline_id: TimelineId,
    /// Inclusive lower bound on the entry's timeline order time.
    pub since: Option<Timestamp>,
    /// Exclusive upper bound on the entry's timeline order time.
    pub until: Option<Timestamp>,
}

/// Position in feed or timeline entry order.
/// Carries the immutable order key of the last entry on a page:
/// `(order_time, entry_id)` is a total order because `entry_id` is unique
/// and `order_time` is frozen at entry discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryCursor {
    pub order_time: Timestamp,
    pub entry_id: EntryId,
}

impl From<&Entry> for EntryCursor {
    fn from(entry: &Entry) -> Self {
        Self {
            order_time: entry.order_time(),
            entry_id: *entry.id(),
        }
    }
}

/// A page of entries in timeline display order.
pub type TimelineEntries = Connection<Entry>;

/// Query for timeline entry changes observed after a known seq.
#[derive(Debug, Clone)]
pub struct TimelineEntryChangesQuery {
    pub timeline_id: TimelineId,
    pub since: i64,
    pub limit: usize,
}

pub(crate) trait TimelineEntryChangeIteratorExt<E>:
    ExactSizeIterator<Item = (i64, Result<TimelineEntryChange, E>)> + Sized
{
    /// A partial page advances through its last row. A complete page reaches the timeline's position.
    fn collect_changes(
        self,
        query: &TimelineEntryChangesQuery,
        last_seq: i64,
    ) -> Result<TimelineEntryChangesPage, E> {
        let has_more = self.len() > query.limit;
        let mut seq = query.since;
        let changes = self
            .take(query.limit)
            .map(|(row_seq, change)| {
                seq = row_seq;
                change
            })
            .collect::<Result<_, _>>()?;
        Ok(TimelineEntryChangesPage {
            changes,
            seq: if has_more { seq } else { last_seq },
            has_more,
        })
    }
}

impl<I, E> TimelineEntryChangeIteratorExt<E> for I where
    I: ExactSizeIterator<Item = (i64, Result<TimelineEntryChange, E>)>
{
}

/// One timeline entry change, applied by clients in seq order.
#[derive(Debug, Clone)]
pub enum TimelineEntryChange {
    /// Insert or overwrite the entry at its `(order_time, entry_id)` position.
    Upsert(Box<Entry>),
    /// Remove the entry identified by `entry_id`.
    Remove { entry_id: EntryId },
}

/// Page of timeline entry changes for incremental sync.
#[derive(Debug, Clone, Default)]
pub struct TimelineEntryChangesPage {
    pub changes: Vec<TimelineEntryChange>,
    /// Seq the client remembers after applying this page.
    /// Equals the server position when `has_more` is false.
    pub seq: i64,
    pub has_more: bool,
}
