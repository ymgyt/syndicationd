use synd_feed::{
    entry::{Entry, EntryId},
    types::{FeedMeta, FeedUrl},
};

use super::document::verify_document_key;
use crate::{RegistryDbError, RegistryDbResult};

pub(super) fn decode_stored_entry(entry_id: &str, entry_json: &str) -> RegistryDbResult<Entry> {
    let relational = EntryId::parse(entry_id)
        .map_err(|err| RegistryDbError::invariant(format!("invalid entry id {entry_id}: {err}")))?;
    let entry = serde_json::from_str::<Entry>(entry_json).map_err(RegistryDbError::permanent)?;
    verify_document_key("entry id", &relational, entry.id()).map_err(RegistryDbError::permanent)?;
    Ok(entry)
}

pub(super) fn decode_stored_feed_meta(
    feed_url: &str,
    meta_json: &str,
) -> RegistryDbResult<FeedMeta> {
    let relational = FeedUrl::parse(feed_url)
        .map_err(|err| RegistryDbError::invariant(format!("invalid feed URL {feed_url}: {err}")))?;
    let meta = serde_json::from_str::<FeedMeta>(meta_json).map_err(RegistryDbError::permanent)?;
    verify_document_key("feed URL", &relational, meta.url()).map_err(RegistryDbError::permanent)?;
    Ok(meta)
}
