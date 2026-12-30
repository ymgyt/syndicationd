use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synd_domain::feed::entry::{Entry, EntryId};
use thiserror::Error;

use crate::{query::Page, subscription::SubscriberId, timeline::TimelineId};

#[derive(Debug, Clone)]
pub struct TimelinesQuery {
    pub subscriber_id: SubscriberId,
}

/// Query for the current entries in a timeline.
#[derive(Debug, Clone)]
pub struct TimelineEntriesQuery {
    pub timeline_id: TimelineId,
    pub after: Option<TimelineEntryCursor>,
    pub first: usize,
    /// Inclusive lower bound on the entry's timeline order time.
    pub since: Option<Timestamp>,
    /// Exclusive upper bound on the entry's timeline order time.
    pub until: Option<Timestamp>,
}

/// Opaque pagination cursor for timeline entry ordering.
/// Carries the immutable order key of the last entry on a page:
/// `(order_time, entry_id)` is a total order because `entry_id` is unique
/// and `order_time` is frozen at entry discovery.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEntryCursor {
    order_time: Timestamp,
    entry_id: EntryId,
}

impl TimelineEntryCursor {
    pub fn new(order_time: Timestamp, entry_id: EntryId) -> Self {
        Self {
            order_time,
            entry_id,
        }
    }

    pub fn decode(value: &str) -> Result<Self, TimelineEntryCursorError> {
        serde_json::from_str(value).map_err(TimelineEntryCursorError::Invalid)
    }

    pub fn encode(&self) -> String {
        serde_json::to_string(self).expect("timeline entry cursor serialization should not fail")
    }

    pub fn order_time(&self) -> Timestamp {
        self.order_time
    }

    pub fn entry_id(&self) -> &EntryId {
        &self.entry_id
    }
}

impl fmt::Display for TimelineEntryCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.encode())
    }
}

/// Error returned when decoding a timeline entry cursor.
#[derive(Debug, Error)]
pub enum TimelineEntryCursorError {
    #[error("invalid timeline entry cursor: {0}")]
    Invalid(serde_json::Error),
}

impl From<&Entry> for TimelineEntryCursor {
    fn from(entry: &Entry) -> Self {
        Self::new(entry.order_time(), *entry.id())
    }
}

/// A page of entries in timeline display order.
pub type TimelineEntriesPage = Page<Entry, TimelineEntryCursor>;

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
        let cursor = TimelineEntryCursor::new(
            "2026-05-24T12:00:00Z".parse().unwrap(),
            EntryId::from_digest([0xab; 32]),
        );
        assert_eq!(
            serde_json::to_value(&cursor).unwrap()["entryId"],
            "ab".repeat(32)
        );
        assert_eq!(
            TimelineEntryCursor::decode(&cursor.encode()).unwrap(),
            cursor
        );
    }
}
