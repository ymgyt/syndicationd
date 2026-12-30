use synd_feed::entry::{self, EntryId, EntryOrderKey, SyndEntry};
use toasty::{Deferred, Json, Model, schema::QueryMany, stmt::in_list};

use super::{Feed, FeedId};
use crate::{RegistryDbError, sqlite::document::verify_document_key};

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
    document: Json<entry::Entry>,
    order_time: String,
}

impl Entry {
    pub(crate) fn for_ids(ids: &[EntryId]) -> QueryMany<Self> {
        Self::filter(in_list(
            Self::fields().id(),
            ids.iter().map(EntryId::as_str).collect::<Vec<_>>(),
        ))
    }
}

impl TryFrom<Entry> for entry::Entry {
    type Error = RegistryDbError;

    fn try_from(row: Entry) -> Result<Self, Self::Error> {
        let id = EntryId::parse(row.id).map_err(RegistryDbError::permanent)?;
        let entry = row.document.0;
        verify_document_key("entry id", &id, entry.id()).map_err(RegistryDbError::permanent)?;
        Ok(entry)
    }
}

impl TryFrom<Entry> for SyndEntry {
    type Error = RegistryDbError;

    fn try_from(row: Entry) -> Result<Self, Self::Error> {
        let order_time = row.order_time.parse().map_err(RegistryDbError::permanent)?;
        Ok(Self::builder()
            .entry(entry::Entry::try_from(row)?)
            .order_key(EntryOrderKey::from_datetime(order_time))
            .build())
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
