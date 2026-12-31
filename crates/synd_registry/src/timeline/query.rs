use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synd_domain::{
    Timeline,
    feed::entry::{Entry, EntryId},
    timeline::TimelineName,
};
use thiserror::Error;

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

/// Opaque pagination cursor for entry ordering.
/// Carries the immutable order key of the last entry on a page:
/// `(order_time, entry_id)` is a total order because `entry_id` is unique
/// and `order_time` is frozen at entry discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryCursor {
    order_time: Timestamp,
    entry_id: EntryId,
}

impl EntryCursor {
    pub fn new(order_time: Timestamp, entry_id: EntryId) -> Self {
        Self {
            order_time,
            entry_id,
        }
    }

    pub fn decode(value: &str) -> Result<Self, EntryCursorError> {
        serde_json::from_str(value).map_err(EntryCursorError::Invalid)
    }

    pub fn encode(&self) -> String {
        serde_json::to_string(self).expect("entry cursor serialization should not fail")
    }

    pub fn order_time(&self) -> Timestamp {
        self.order_time
    }

    pub fn entry_id(&self) -> &EntryId {
        &self.entry_id
    }
}

impl fmt::Display for EntryCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.encode())
    }
}

/// Error returned when decoding a entry cursor.
#[derive(Debug, Error)]
pub enum EntryCursorError {
    #[error("invalid entry cursor: {0}")]
    Invalid(serde_json::Error),
}

impl From<&Entry> for EntryCursor {
    fn from(entry: &Entry) -> Self {
        Self::new(entry.order_time(), *entry.id())
    }
}

/// A page of entries in timeline display order.
pub type TimelineEntries = Connection<Entry>;

/// Query for timeline changes observed after a known seq.
#[derive(Debug, Clone)]
pub struct TimelineChangesQuery {
    pub timeline_id: TimelineId,
    pub since: i64,
    pub limit: usize,
}

pub(crate) trait TimelineChangeIteratorExt<E>:
    ExactSizeIterator<Item = (i64, Result<TimelineChange, E>)> + Sized
{
    /// A partial page advances through its last row. A complete page reaches the timeline's position.
    fn collect_changes(
        self,
        query: &TimelineChangesQuery,
        last_seq: i64,
    ) -> Result<TimelineChangesPage, E> {
        let has_more = self.len() > query.limit;
        let mut seq = query.since;
        let changes = self
            .take(query.limit)
            .map(|(row_seq, change)| {
                seq = row_seq;
                change
            })
            .collect::<Result<_, _>>()?;
        Ok(TimelineChangesPage {
            changes,
            seq: if has_more { seq } else { last_seq },
            has_more,
        })
    }
}

impl<I, E> TimelineChangeIteratorExt<E> for I where
    I: ExactSizeIterator<Item = (i64, Result<TimelineChange, E>)>
{
}

/// One timeline change, applied by clients in seq order.
#[derive(Debug, Clone)]
pub enum TimelineChange {
    /// Insert or overwrite the entry at its `(order_time, entry_id)` position.
    Upsert(Box<Entry>),
    /// Remove the entry identified by `entry_id`.
    Remove { entry_id: EntryId },
}

/// Page of timeline changes for incremental sync.
#[derive(Debug, Clone, Default)]
pub struct TimelineChangesPage {
    pub changes: Vec<TimelineChange>,
    /// Seq the client remembers after applying this page.
    /// Equals the server position when `has_more` is false.
    pub seq: i64,
    pub has_more: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_entry_cursor_roundtrips_as_opaque_string() {
        let cursor = EntryCursor::new(
            "2026-05-24T12:00:00Z".parse().unwrap(),
            EntryId::from_digest([0xab; 32]),
        );
        assert_eq!(
            serde_json::to_value(&cursor).unwrap()["entryId"],
            "ab".repeat(32)
        );
        assert_eq!(EntryCursor::decode(&cursor.encode()).unwrap(), cursor);
    }
}
