use synd_feed::types;
use toasty::{Deferred, Model, schema::QueryMany, stmt::in_list};
use uuid::Uuid;

use super::{AsDb, CrawlTarget, Entry, FeedEntry, FeedSnapshot, FeedSubscription, FeedUrl};
use crate::{RegistryDbError, RegistryDbResult, feed, sqlite::document::verify_document_key};

/// Toasty panics on range comparisons of embedded UUIDs in SQLite.
pub(crate) type FeedId = Uuid;

impl AsDb for feed::FeedId {
    type Db = FeedId;

    fn as_db(&self) -> FeedId {
        self.as_uuid()
    }
}

/// A registered feed endpoint, including feeds that have never been crawled.
#[derive(Debug, Model)]
#[table = "feed"]
pub(crate) struct Feed {
    #[key]
    pub(crate) id: FeedId,
    #[unique]
    pub(crate) url: FeedUrl,
    #[has_many]
    pub(crate) subscriptions: Deferred<Vec<FeedSubscription>>,
    #[has_one]
    pub(crate) snapshot: Deferred<Option<FeedSnapshot>>,
    #[has_one]
    pub(crate) target: Deferred<Option<CrawlTarget>>,
    #[has_many]
    memberships: Deferred<Vec<FeedEntry>>,
    #[has_many(via = memberships.entry)]
    current_entries: Deferred<Vec<Entry>>,
}

impl Feed {
    pub(crate) fn for_ids(ids: &[feed::FeedId]) -> QueryMany<Self> {
        let ids = ids.iter().map(AsDb::as_db).collect::<Vec<_>>();
        Self::filter(in_list(Self::fields().id(), ids))
    }

    pub(crate) fn for_urls(urls: &[types::FeedUrl]) -> QueryMany<Self> {
        let urls = urls.iter().map(FeedUrl::from).collect::<Vec<_>>();
        Self::filter(in_list(Self::fields().url(), urls))
    }

    pub(crate) fn into_metadata(self) -> RegistryDbResult<Option<types::FeedMeta>> {
        let Some(snapshot) = self.snapshot.into_inner() else {
            return Ok(None);
        };
        let url = types::FeedUrl::try_from(self.url).map_err(RegistryDbError::permanent)?;
        let meta = snapshot.meta.0;
        verify_document_key("feed URL", &url, meta.url()).map_err(RegistryDbError::permanent)?;
        Ok(Some(meta))
    }

    pub(crate) fn entries_for_url(url: &types::FeedUrl, limit: usize) -> QueryMany<Entry> {
        Self::filter_by_url(FeedUrl::from(url))
            .current_entries()
            .order_by(Entry::fields().order_time().desc())
            .order_by(Entry::fields().id().desc())
            .limit(limit)
    }
}
