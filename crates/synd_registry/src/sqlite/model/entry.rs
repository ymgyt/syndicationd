use jiff::Timestamp;
use synd_domain::feed::entry::{EntryContext, EntryInner, OrderTime};
use toasty::{Deferred, Json, Model, schema::QueryMany, stmt::in_list};

use super::{Feed, FeedId};
use crate::RegistryDbError;

/// A catalog entry with the display order assigned when it was discovered.
#[derive(Debug, Model)]
#[table = "entry"]
#[unique(feed_id, id)]
pub(crate) struct Entry {
    #[key]
    #[column("entry_id")]
    id: String,
    pub(super) feed_id: FeedId,
    #[belongs_to(key = feed_id, references = id)]
    feed: Deferred<Feed>,
    #[column("entry_json", type = text)]
    document: Json<EntryInner>,
    order_time: Timestamp,
}

impl Entry {
    pub(crate) fn for_ids(ids: &[synd_domain::EntryId]) -> QueryMany<Self> {
        Self::filter(in_list(
            Self::fields().id(),
            ids.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ))
    }
}

impl TryFrom<Entry> for synd_domain::Entry {
    type Error = RegistryDbError;

    fn try_from(row: Entry) -> Result<Self, Self::Error> {
        let ctx = EntryContext {
            id: row.id.parse().map_err(RegistryDbError::permanent)?,
            feed_id: row.feed_id.into(),
            order_time: OrderTime::new_unchecked(row.order_time),
        };
        Ok(Self::new(ctx, row.document.0))
    }
}

/// Membership of a catalog entry in the feed's latest snapshot.
#[derive(Debug, Model)]
#[table = "feed_entry"]
#[key(partition = feed_id, local = entry_id)]
pub(crate) struct FeedEntry {
    feed_id: FeedId,
    #[belongs_to(key = feed_id, references = id)]
    feed: Deferred<Feed>,
    entry_id: String,
    // entry_id uniquely identifies the catalog row. SQLite also checks its feed_id.
    #[belongs_to(key = entry_id, references = id)]
    entry: Deferred<Entry>,
}
