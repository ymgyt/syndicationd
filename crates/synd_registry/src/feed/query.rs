use domain::FeedId;

use crate::query::{EntryCursor, EntrySortKey, Query};

/// Entries in a feed's latest snapshot.
pub type FeedEntriesQuery = Query<EntrySortKey, EntryCursor, FeedEntriesCondition>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FeedEntriesCondition {
    pub feed_id: FeedId,
}
