use domain::FeedId;

use crate::query::{EntryCursor, EntrySortKey, Query};

/// Entries in a feed's latest snapshot.
pub type FeedEntriesQuery = Query<EntrySortKey, EntryCursor, FeedEntriesCondition>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FeedEntriesCondition {
    pub(crate) feed_id: FeedId,
}

impl FeedEntriesCondition {
    pub fn new(feed_id: FeedId) -> Self {
        Self { feed_id }
    }
}
