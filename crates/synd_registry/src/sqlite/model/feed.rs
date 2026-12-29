use synd_feed::types;
use toasty::{Deferred, Embed, Model, schema::QueryMany, stmt::in_list};
use uuid::Uuid;

use super::{AsDb, CrawlTarget, Entry, FeedEntry, FeedSnapshot, FeedSubscription, FeedUrl};
use crate::{RegistryDbError, RegistryDbResult, feed, sqlite::document::verify_document_key};

/// Feed identity stored as a SQLite UUID blob.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
pub(crate) struct FeedId(Uuid);

impl From<FeedId> for feed::FeedId {
    fn from(id: FeedId) -> Self {
        id.0.into()
    }
}

impl AsDb for feed::FeedId {
    type Db = FeedId;

    fn as_db(&self) -> FeedId {
        FeedId(self.as_uuid())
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
    #[cfg(test)]
    pub(crate) async fn find_or_create_id(
        executor: &mut impl toasty::Executor,
        url: &types::FeedUrl,
    ) -> RegistryDbResult<FeedId> {
        let url = FeedUrl::from(url);
        if let Some(id) = Self::filter_by_url(url.clone())
            .select(Self::fields().id())
            .first()
            .exec(executor)
            .await?
        {
            return Ok(id);
        }
        let id = feed::FeedId::generate().as_db();
        Self::create().id(id).url(url).exec(executor).await?;
        Ok(id)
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
