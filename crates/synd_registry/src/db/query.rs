use std::{collections::HashMap, hash::Hash};

use domain::{Entry, Feed, Subscription, SubscriptionId, Timeline, TimelineId, feed::FeedUrl};
use toasty::schema::QueryMany;

use crate::{
    FeedId, RegistryDbError, RegistryDbResult,
    crawl::state::{CrawlState, LastCrawlResult},
    query::{
        Connection, ConnectionIteratorExt, FeedEntriesQuery, Pagination, Sort, SubscriptionCursor,
        SubscriptionSortKey, TimelineEntriesQuery, TimelineEntryChange,
        TimelineEntryChangeIteratorExt, TimelineEntryChangesPage, TimelineEntryChangesQuery,
        TimelinesQuery,
    },
};

use super::{
    CHUNK_SIZE, Db, Transaction,
    model::{self, AsDb},
};

impl Transaction<'_> {
    /// Restricts the page to matching feeds when IDs are supplied.
    pub(crate) async fn list_subscriptions(
        &mut self,
        sort: Sort<SubscriptionSortKey>,
        pagination: Pagination<SubscriptionCursor>,
        feed_ids: Option<impl IntoIterator<Item = FeedId>>,
    ) -> RegistryDbResult<Connection<Subscription>> {
        let feed_ids = feed_ids.map(|ids| ids.into_iter().map(|id| id.as_db()).collect::<Vec<_>>());
        if feed_ids.as_ref().is_some_and(Vec::is_empty) {
            return Ok(Connection::default());
        }
        model::Subscription::page(sort, &pagination, feed_ids)
            .exec(&mut self.inner)
            .await?
            .into_iter()
            .map(Subscription::try_from)
            .collect_connection(pagination.first)
    }
}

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
        self.load_subscriptions(ids, model::Subscription::for_ids, |sub| sub.id)
            .await
    }

    pub(crate) async fn batch_get_subscriptions_by_feed_id(
        &self,
        feed_ids: &[FeedId],
    ) -> RegistryDbResult<HashMap<FeedId, Subscription>> {
        self.load_subscriptions(feed_ids, model::Subscription::for_feed_ids, |sub| {
            sub.feed_id
        })
        .await
    }

    async fn load_subscriptions<K: Eq + Hash>(
        &self,
        ids: &[K],
        query: fn(&[K]) -> QueryMany<model::Subscription>,
        key: fn(&Subscription) -> K,
    ) -> RegistryDbResult<HashMap<K, Subscription>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        self.with_read_tx(async |tx| {
            let mut subscriptions = HashMap::with_capacity(ids.len());
            for ids in ids.chunks(CHUNK_SIZE) {
                let rows = query(ids).exec(&mut tx.inner).await?;
                for row in rows {
                    let subscription = Subscription::try_from(row)?;
                    subscriptions.insert(key(&subscription), subscription);
                }
            }
            Ok(subscriptions)
        })
        .await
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
                let urls = urls.iter().map(FeedUrl::as_str).collect();
                let rows = model::CrawlState::for_urls(urls)
                    .exec(&mut tx.inner)
                    .await?;
                for row in rows {
                    let last = LastCrawlResult::try_from(&row)?;
                    let url = FeedUrl::parse(&row.url).map_err(RegistryDbError::permanent)?;
                    results.insert(url, last);
                }
            }
            Ok(results)
        })
        .await
    }

    /// Returns registered feeds matching the requested IDs.
    pub(crate) async fn batch_get_feeds(
        &self,
        feed_ids: &[FeedId],
    ) -> RegistryDbResult<HashMap<FeedId, Feed>> {
        if feed_ids.is_empty() {
            return Ok(HashMap::new());
        }
        self.with_read_tx(async |tx| {
            let mut feeds = HashMap::with_capacity(feed_ids.len());
            for ids in feed_ids.chunks(CHUNK_SIZE) {
                let rows = model::Feed::for_ids(ids).exec(&mut tx.inner).await?;
                for row in rows {
                    let feed = Feed::from(row);
                    feeds.insert(feed.id(), feed);
                }
            }
            Ok(feeds)
        })
        .await
    }

    /// Lists current entries for one feed in the requested order.
    pub(crate) async fn list_feed_entries(
        &self,
        query: FeedEntriesQuery,
    ) -> RegistryDbResult<Connection<Entry>> {
        self.with_read_tx(async |tx| {
            model::Feed::entries_for(&query)
                .exec(&mut tx.inner)
                .await?
                .into_iter()
                .map(Entry::try_from)
                .collect_connection(query.pagination.first)
        })
        .await
    }

    /// Lists active timelines in the requested order.
    pub(crate) async fn list_timelines(
        &self,
        query: TimelinesQuery,
    ) -> RegistryDbResult<Connection<Timeline>> {
        self.with_read_tx(async |tx| {
            model::Timeline::page(&query)
                .exec(&mut tx.inner)
                .await?
                .into_iter()
                .map(|row| Ok(Timeline::from(row)))
                .collect_connection(query.pagination.first)
        })
        .await
    }

    pub(crate) async fn batch_get_timelines(
        &self,
        ids: &[TimelineId],
    ) -> RegistryDbResult<HashMap<TimelineId, Timeline>> {
        self.with_read_tx(async |tx| {
            let mut timelines = HashMap::with_capacity(ids.len());
            for ids in ids.chunks(CHUNK_SIZE) {
                let rows = model::Timeline::for_ids(ids).exec(&mut tx.inner).await?;
                for row in rows {
                    let timeline = Timeline::from(row);
                    timelines.insert(timeline.id(), timeline);
                }
            }
            Ok(timelines)
        })
        .await
    }

    /// Lists the current entries in timeline order.
    pub(crate) async fn list_timeline_entries(
        &self,
        query: TimelineEntriesQuery,
    ) -> RegistryDbResult<Connection<Entry>> {
        self.with_read_tx(async |tx| {
            model::TimelineEntry::for_timeline(&query)
                .exec(&mut tx.inner)
                .await?
                .into_iter()
                .map(Entry::try_from)
                .collect_connection(query.pagination.first)
        })
        .await
    }

    /// Lists changes after a known position in this timeline.
    pub(crate) async fn list_timeline_entry_changes(
        &self,
        query: TimelineEntryChangesQuery,
    ) -> RegistryDbResult<TimelineEntryChangesPage> {
        self.with_read_tx(async |tx| {
            let timeline_id = query.timeline_id.as_db();
            let Some(last_seq) = model::Timeline::last_seq_for(timeline_id)
                .exec(&mut tx.inner)
                .await?
            else {
                return Ok(TimelineEntryChangesPage::default());
            };

            model::TimelineEntry::changes_since(&query)
                .exec(&mut tx.inner)
                .await?
                .into_iter()
                .map(|row| (row.seq, TimelineEntryChange::try_from(row)))
                .collect_changes(&query, last_seq)
        })
        .await
    }
}
