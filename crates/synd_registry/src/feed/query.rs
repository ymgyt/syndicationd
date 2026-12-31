use synd_domain::{Entry, FeedId};

use crate::query::{EntryCursor, EntrySortKey, Page, Query};

/// Entries in a feed's latest snapshot.
pub type FeedEntriesQuery = Query<EntrySortKey, EntryCursor, FeedEntriesCondition>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FeedEntriesCondition {
    pub feed_id: FeedId,
}

/// A page of current feed entries in the requested order.
pub type FeedEntriesPage = Page<Entry, EntryCursor>;
