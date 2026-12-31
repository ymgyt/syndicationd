#![allow(
    clippy::unused_async_trait_impl,
    reason = "pure and I/O stages share an asynchronous interface"
)]

mod apply_feed_update;
mod build_feed_update;
mod deduplicate_entries;
mod determine_entry_change;
mod identify_entry;
mod load_stored_entries;
pub(super) mod remove_query_params;
mod split_rss_categories;

pub(super) use apply_feed_update::ApplyFeedUpdate;
pub(super) use build_feed_update::BuildFeedUpdate;
pub(super) use deduplicate_entries::DeduplicateEntries;
pub(super) use determine_entry_change::DetermineEntryChange;
pub(super) use identify_entry::IdentifyEntry;
pub(super) use load_stored_entries::LoadStoredEntries;
pub(super) use remove_query_params::RemoveQueryParams;
pub(super) use split_rss_categories::SplitRssCategories;

use synd_domain::feed::entry::{EntryId, EntryInner};
use synd_feed::entry::{Entry, SyndEntry};

/// An observation whose ID was fixed before link and category normalization.
pub(super) struct IdentifiedEntry {
    id: EntryId,
    inner: EntryInner,
}

pub(super) struct EntryWithPrevious {
    observed: Entry,
    previous: Option<SyndEntry>,
}
