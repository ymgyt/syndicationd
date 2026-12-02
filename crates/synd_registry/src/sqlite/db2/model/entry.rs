use synd_feed::entry::{self, EntryId};
use toasty::{Deferred, Json, Model};

use super::{Feed, FeedPk};
use crate::{RegistryDbError, db::document::verify_document_key};

/// A catalog entry with the display order assigned when it was discovered.
#[derive(Debug, Model)]
#[table = "entry"]
#[unique(feed_pk, id)]
pub(crate) struct Entry {
    #[key]
    #[column("entry_id")]
    id: String,
    feed_pk: FeedPk,
    #[column("entry_json", type = text)]
    document: Json<entry::Entry>,
    order_time: String,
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

/// Membership of a catalog entry in the feed's latest snapshot.
#[derive(Debug, Model)]
#[table = "feed_entry"]
#[key(partition = feed_pk, local = entry_id)]
pub(crate) struct FeedEntry {
    feed_pk: FeedPk,
    #[belongs_to(key = feed_pk, references = pk)]
    feed: Deferred<Feed>,
    entry_id: String,
    // entry_id uniquely identifies the catalog row. SQLite also checks its feed_pk.
    #[belongs_to(key = entry_id, references = id)]
    entry: Deferred<Entry>,
}
