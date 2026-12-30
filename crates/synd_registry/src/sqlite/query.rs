use std::collections::{BTreeSet, HashMap};

use synd_domain::subscription::{Subscription, SubscriptionId};
use synd_feed::types::{FeedMeta, FeedUrl};

use crate::{
    FeedId, RegistryDbError, RegistryDbResult,
    crawl::state::{CrawlState, LastCrawlResult},
    query::{
        FeedEntriesPage, PageIteratorExt, Subscriptions, SubscriptionsQuery, TimelineChange,
        TimelineChangeIteratorExt, TimelineChangesPage, TimelineChangesQuery, TimelineEntriesPage,
        TimelineEntriesQuery, TimelineEntry, TimelinesQuery,
    },
    sqlite::pagination::PageSizeExt,
    timeline::{Timeline, TimelineId},
};

use super::{
    CHUNK_SIZE, Db,
    model::{self, AsDb},
};

impl Db {
    /// Loads the URL's last crawl, or `None` if it has never been crawled.
    pub(crate) async fn find_crawl_state(
        &self,
        feed_url: &FeedUrl,
    ) -> RegistryDbResult<Option<CrawlState>> {
        self.with_read_tx(async |tx| tx.find_crawl_state(feed_url).await)
            .await
    }

    #[expect(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "pending SQLite subscription ID support"
    )]
    pub(crate) async fn batch_get_subscriptions(
        &self,
        _ids: &[SubscriptionId],
    ) -> RegistryDbResult<HashMap<SubscriptionId, Subscription>> {
        // TODO: Load subscriptions by ID once SQLite stores subscription IDs.
        Err(RegistryDbError::Permanent(
            "subscription IDs are not yet persisted".into(),
        ))
    }

    #[expect(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "pending SQLite subscription ID support"
    )]
    pub(crate) async fn list_subscriptions(
        &self,
        _query: SubscriptionsQuery,
    ) -> RegistryDbResult<Subscriptions> {
        // TODO: Page subscriptions once SQLite stores subscription IDs.
        Err(RegistryDbError::Permanent(
            "subscription IDs are not yet persisted".into(),
        ))
    }

    /// Lists the last completed crawl for requested URLs with a stored result.
    pub(crate) async fn list_last_crawl_results(
        &self,
        feed_urls: &[FeedUrl],
    ) -> RegistryDbResult<HashMap<FeedUrl, LastCrawlResult>> {
        if feed_urls.is_empty() {
            return Ok(HashMap::new());
        }
        self.with_read_tx(async |tx| {
            let mut results = HashMap::new();
            for urls in feed_urls.chunks(1_000) {
                let urls = urls.iter().map(model::FeedUrl::from).collect();
                let rows = model::CrawlState::for_urls(urls)
                    .exec(&mut tx.inner)
                    .await?;
                for row in rows {
                    let last = LastCrawlResult::try_from(&row)?;
                    let url = FeedUrl::try_from(row.url).map_err(RegistryDbError::permanent)?;
                    results.insert(url, last);
                }
            }
            Ok(results)
        })
        .await
    }

    /// Lists metadata for requested feeds with a stored snapshot.
    pub(crate) async fn list_feed_metadata(
        &self,
        feed_ids: &[FeedId],
    ) -> RegistryDbResult<HashMap<FeedId, FeedMeta>> {
        if feed_ids.is_empty() {
            return Ok(HashMap::new());
        }
        self.with_read_tx(async |tx| {
            let mut metadata = HashMap::new();
            for ids in feed_ids.chunks(CHUNK_SIZE) {
                let feeds = model::Feed::for_ids(ids)
                    .include(model::Feed::fields().snapshot())
                    .exec(&mut tx.inner)
                    .await?;
                for feed in feeds {
                    let id = feed.id.into();
                    if let Some(meta) = feed.into_metadata()? {
                        metadata.insert(id, meta);
                    }
                }
            }
            Ok(metadata)
        })
        .await
    }

    /// Returns a page of current entries per requested URL, newest first.
    pub(crate) async fn list_feed_entries(
        &self,
        feed_urls: &[FeedUrl],
        limit_per_feed: usize,
    ) -> RegistryDbResult<HashMap<FeedUrl, FeedEntriesPage>> {
        if feed_urls.is_empty() {
            return Ok(HashMap::new());
        }
        self.with_read_tx(async |tx| {
            let mut pages = HashMap::new();
            for url in BTreeSet::from_iter(feed_urls) {
                let rows = model::Feed::entries_for_url(url, limit_per_feed.with_lookahead())
                    .exec(&mut tx.inner)
                    .await?;
                let page = FeedEntriesPage::from_rows(
                    rows.into_iter().map(TryInto::try_into),
                    limit_per_feed,
                )?;
                pages.insert(url.clone(), page);
            }
            Ok(pages)
        })
        .await
    }

    /// Lists the subscriber's timelines in name order.
    pub(crate) async fn list_timelines(
        &self,
        query: TimelinesQuery,
    ) -> RegistryDbResult<Vec<Timeline>> {
        model::Timeline::list(&mut self.inner.clone(), query.subscriber_id.as_db()).await
    }

    /// Loads the timeline by ID, returning None after logical deletion.
    pub(crate) async fn find_timeline(
        &self,
        timeline_id: TimelineId,
    ) -> RegistryDbResult<Option<Timeline>> {
        model::Timeline::find(&mut self.inner.clone(), timeline_id).await
    }

    /// Lists the current entries in timeline order.
    pub(crate) async fn list_timeline_entries(
        &self,
        query: TimelineEntriesQuery,
    ) -> RegistryDbResult<TimelineEntriesPage> {
        self.with_read_tx(async |tx| {
            model::TimelineEntry::for_timeline(&query)
                .exec(&mut tx.inner)
                .await?
                .into_iter()
                .map(TimelineEntry::try_from)
                .collect_page(query.first, |entry| entry.into())
        })
        .await
    }

    /// Lists changes after a known position in this timeline.
    pub(crate) async fn list_timeline_changes(
        &self,
        query: TimelineChangesQuery,
    ) -> RegistryDbResult<TimelineChangesPage> {
        self.with_read_tx(async |tx| {
            let timeline_id = query.timeline_id.as_db();
            let Some(last_seq) = model::Timeline::last_seq_for(timeline_id)
                .exec(&mut tx.inner)
                .await?
            else {
                return Ok(TimelineChangesPage::default());
            };

            model::TimelineEntry::changes_since(&query)
                .exec(&mut tx.inner)
                .await?
                .into_iter()
                .map(|row| (row.seq, TimelineChange::try_from(row)))
                .collect_changes(&query, last_seq)
        })
        .await
    }
}
