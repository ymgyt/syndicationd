use synd_feed::{
    entry::{Entry, EntryId},
    types::{FeedMeta, FeedUrl},
};

use super::error::{SqliteError, SqliteResult};
use crate::crawl::policy::CrawlPolicy;
use crate::db::document::verify_document_key;

pub(super) fn encode_crawl_policy_json(policy: CrawlPolicy) -> SqliteResult<String> {
    Ok(serde_json::to_string(&policy)?)
}

pub(super) fn decode_crawl_policy_json(policy_json: &str) -> SqliteResult<CrawlPolicy> {
    Ok(serde_json::from_str(policy_json)?)
}

pub(super) fn encode_entry_json(entry: &Entry) -> SqliteResult<String> {
    Ok(serde_json::to_string(entry)?)
}

pub(super) fn decode_stored_entry(entry_id: &str, entry_json: &str) -> SqliteResult<Entry> {
    let relational = EntryId::parse(entry_id).map_err(|err| {
        SqliteError::decode_message(format!("invalid entry id {entry_id}: {err}"))
    })?;
    let entry = serde_json::from_str::<Entry>(entry_json)?;
    verify_document_key("entry id", &relational, entry.id())?;
    Ok(entry)
}

pub(super) fn encode_feed_meta_json(meta: &FeedMeta) -> SqliteResult<String> {
    Ok(serde_json::to_string(meta)?)
}

pub(super) fn decode_stored_feed_meta(feed_url: &str, meta_json: &str) -> SqliteResult<FeedMeta> {
    let relational = FeedUrl::parse(feed_url).map_err(|err| {
        SqliteError::decode_message(format!("invalid feed URL {feed_url}: {err}"))
    })?;
    let meta = serde_json::from_str::<FeedMeta>(meta_json)?;
    verify_document_key("feed URL", &relational, meta.url())?;
    Ok(meta)
}
