use std::collections::HashMap;

use synd_domain::{Entry, Feed, Subscription, SubscriptionId, Timeline, TimelineId};
use synd_feed::types::FeedUrl;

use crate::{
    FeedId, RegistryDbError, RegistryDbResult,
    crawl::state::{CrawlState, LastCrawlResult},
    query::{
        FeedEntriesPage, PageIteratorExt, Subscriptions, SubscriptionsQuery, TimelineChange,
        TimelineChangeIteratorExt, TimelineChangesPage, TimelineChangesQuery, TimelineEntriesPage,
        TimelineEntriesQuery,
    },
    sqlite::pagination::PageSizeExt,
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

    pub(crate) async fn batch_get_subscriptions(
        &self,
        ids: &[SubscriptionId],
    ) -> RegistryDbResult<HashMap<SubscriptionId, Subscription>> {
        self.with_read_tx(async |tx| {
            let mut subscriptions = HashMap::with_capacity(ids.len());
            for ids in ids.chunks(CHUNK_SIZE) {
                let rows = model::Subscription::for_ids(ids)
                    .exec(&mut tx.inner)
                    .await?;
                for row in rows {
                    let subscription = Subscription::try_from(row)?;
                    subscriptions.insert(subscription.id, subscription);
                }
            }
            Ok(subscriptions)
        })
        .await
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

    /// Returns requested feeds with their latest stored snapshot.
    pub(crate) async fn batch_get_feeds(
        &self,
        feed_ids: &[FeedId],
    ) -> RegistryDbResult<HashMap<FeedId, Feed>> {
        if feed_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let snapshots = self
            .with_read_tx(async |tx| {
                let mut snapshots = Vec::with_capacity(feed_ids.len());
                for ids in feed_ids.chunks(CHUNK_SIZE) {
                    let feeds = model::Feed::for_ids(ids)
                        .include(model::Feed::fields().snapshot())
                        .exec(&mut tx.inner)
                        .await?;
                    for feed in feeds {
                        let id = feed.id.into();
                        if let Some(meta) = feed.into_metadata()? {
                            snapshots.push((id, meta));
                        }
                    }
                }
                Ok::<_, RegistryDbError>(snapshots)
            })
            .await?;

        snapshots
            .into_iter()
            .map(|(id, meta)| {
                let feed = meta.into_feed(id).map_err(RegistryDbError::permanent)?;
                Ok((id, feed))
            })
            .collect()
    }

    /// Lists current entries for one feed, newest first.
    pub(crate) async fn list_feed_entries(
        &self,
        feed_id: FeedId,
        first: usize,
    ) -> RegistryDbResult<FeedEntriesPage> {
        self.with_read_tx(async |tx| {
            let rows = model::Feed::entries_for_id(feed_id, first.with_lookahead())
                .exec(&mut tx.inner)
                .await?;
            FeedEntriesPage::from_rows(rows.into_iter().map(TryInto::try_into), first)
        })
        .await
    }

    #[expect(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "pending SQLite timeline reads"
    )]
    pub(crate) async fn list_timelines(&self) -> RegistryDbResult<Vec<Timeline>> {
        Err(RegistryDbError::Permanent(
            "listing timelines is not yet implemented".into(),
        ))
    }

    #[expect(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "pending SQLite timeline reads"
    )]
    pub(crate) async fn batch_get_timelines(
        &self,
        _ids: &[TimelineId],
    ) -> RegistryDbResult<HashMap<TimelineId, Timeline>> {
        Err(RegistryDbError::Permanent(
            "loading timelines by ID is not yet implemented".into(),
        ))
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
                .map(Entry::try_from)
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
