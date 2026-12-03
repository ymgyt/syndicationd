use synd_feed::types;
use toasty::{Deferred, Embed, Executor, Model, schema::QueryMany, stmt::in_list};

use super::{CrawlState, CrawlTarget, Entry, FeedEntry, FeedSnapshot, FeedSubscription, FeedUrl};
use crate::{RegistryDbError, RegistryDbResult, db::document::verify_document_key};

/// Internal feed identity shared by the feed row and its foreign keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
pub(crate) struct FeedPk(i64);

/// A registered feed endpoint, including feeds that have never been crawled.
#[derive(Debug, Model)]
#[table = "feed"]
pub(crate) struct Feed {
    #[key]
    #[auto]
    pub(crate) pk: FeedPk,
    #[unique]
    pub(crate) url: FeedUrl,
    #[has_many]
    pub(crate) subscriptions: Deferred<Vec<FeedSubscription>>,
    #[has_one]
    pub(crate) snapshot: Deferred<Option<FeedSnapshot>>,
    #[has_one]
    pub(crate) target: Deferred<Option<CrawlTarget>>,
    #[has_one]
    pub(crate) crawl_state: Deferred<Option<CrawlState>>,
    #[has_many]
    memberships: Deferred<Vec<FeedEntry>>,
    #[has_many(via = memberships.entry)]
    current_entries: Deferred<Vec<Entry>>,
}

impl Feed {
    pub(crate) async fn find_or_create_pk(
        executor: &mut impl Executor,
        url: &types::FeedUrl,
    ) -> RegistryDbResult<FeedPk> {
        let url = FeedUrl::from(url);
        if let Some(pk) = Self::filter_by_url(url.clone())
            .select(Self::fields().pk())
            .first()
            .exec(executor)
            .await?
        {
            return Ok(pk);
        }
        Ok(Self::create().url(url).exec(executor).await?.pk)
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
