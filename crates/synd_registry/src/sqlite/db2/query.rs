use std::collections::{BTreeSet, HashMap};

use synd_feed::types::{FeedMeta, FeedUrl};

use crate::{
    RegistryDbError, RegistryDbResult, Subscription,
    crawl::{
        due::CrawlDueInput,
        request::CrawlRequest,
        state::{CrawlState, LastCrawlResult},
    },
    query::{
        FeedEntriesPage, PageIteratorExt, Subscriptions, SubscriptionsQuery, TimelineChange,
        TimelineChangeIteratorExt, TimelineChangesPage, TimelineChangesQuery, TimelineEntriesPage,
        TimelineEntriesQuery, TimelineEntry, TimelinesQuery,
    },
    sqlite::{error::IntoDbResult, pagination::PageSizeExt},
    timeline::{Timeline, TimelineId},
};

use super::{
    Db,
    model::{self, AsDb},
};

impl Db {
    /// Loads the feed's last crawl, or `None` if it has never been crawled.
    pub(crate) async fn find_crawl_state(
        &self,
        feed_url: &FeedUrl,
    ) -> RegistryDbResult<Option<CrawlState>> {
        model::Feed::filter_by_url(model::FeedUrl::from(feed_url))
            .crawl_state()
            .first()
            .exec(&mut self.inner.clone())
            .await?
            .map(CrawlState::try_from)
            .transpose()
    }

    /// Read target states and pending requests from the same snapshot.
    pub(crate) async fn list_crawl_due_inputs(
        &self,
    ) -> RegistryDbResult<(Vec<CrawlDueInput>, Vec<CrawlRequest>)> {
        type F = model::Feed;

        let query = F::filter(F::fields().target().state().is_active())
            .include(F::fields().target())
            .include(F::fields().crawl_state())
            .order_by(F::fields().url().asc())
            .paginate(1_000);

        self.with_read_tx(async |tx| {
            let mut inputs = Vec::new();
            let mut page = query.exec(&mut tx.inner).await?;
            loop {
                for feed in page.items.drain(..) {
                    inputs.push(CrawlDueInput::try_from(feed)?);
                }
                let Some(next) = page.next(&mut tx.inner).await? else {
                    return Ok((inputs, tx.pending_crawl_requests().await?));
                };
                page = next;
            }
        })
        .await
    }

    /// Lists subscriptions in feed URL order for the given subscriber.
    pub(crate) async fn list_subscriptions(
        &self,
        query: SubscriptionsQuery,
    ) -> RegistryDbResult<Subscriptions> {
        type S = model::view::FeedSubscriptionView;

        S::filter_by_subscriber_id(query.subscriber_id.as_str())
            .filter(S::after_url(query.after.as_ref()))
            .order_by(S::fields().feed_url().asc())
            .limit(query.first.with_lookahead())
            .exec(&mut self.inner.clone())
            .await?
            .into_iter()
            .map(Subscription::try_from)
            .collect_page(query.first, |sub| sub.feed_url.clone())
    }

    /// Lists the last completed crawl for requested feeds with a stored result.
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
                model::Feed::for_urls(urls)
                    .crawl_state()
                    .exec(&mut tx.inner)
                    .await?
                    .into_iter()
                    .try_for_each(|row| -> RegistryDbResult<()> {
                        let last = LastCrawlResult::try_from(&row)?;
                        let url =
                            FeedUrl::try_from(row.feed.url).map_err(RegistryDbError::permanent)?;
                        results.insert(url, last);
                        Ok(())
                    })?;
            }
            Ok(results)
        })
        .await
    }

    /// Lists metadata for requested feeds with a stored snapshot.
    pub(crate) async fn list_feed_metadata(
        &self,
        feed_urls: &[FeedUrl],
    ) -> RegistryDbResult<HashMap<FeedUrl, FeedMeta>> {
        if feed_urls.is_empty() {
            return Ok(HashMap::new());
        }
        self.with_read_tx(async |tx| {
            let mut metadata = HashMap::new();
            for urls in feed_urls.chunks(1_000) {
                let feeds = model::Feed::for_urls(urls)
                    .include(model::Feed::fields().snapshot())
                    .exec(&mut tx.inner)
                    .await?;
                for feed in feeds {
                    if let Some(meta) = feed.into_metadata()? {
                        metadata.insert(meta.url().clone(), meta);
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
        type E = model::view::TimelineEntryView;

        E::filter(E::fields().timeline_id().eq(query.timeline_id.as_db()))
            .filter(E::in_time_range(query.since, query.until))
            .filter(E::after_cursor(query.after.as_ref()))
            .order_by(E::fields().order_time().desc())
            .order_by(E::fields().entry_id().desc())
            .limit(query.first.with_lookahead())
            .exec(&mut self.inner.clone())
            .await?
            .into_iter()
            .map(TimelineEntry::try_from)
            .collect_page(query.first, |entry| entry.cursor.clone())
    }

    /// Lists changes after a known position in this timeline.
    pub(crate) async fn list_timeline_changes(
        &self,
        query: TimelineChangesQuery,
    ) -> RegistryDbResult<TimelineChangesPage> {
        type T = model::Timeline;
        type E = model::view::TimelineEntryChangeView;

        self.with_read_tx(async |tx| {
            let timeline_id = query.timeline_id.as_db();
            let Some(last_seq) = T::last_seq_for(timeline_id).exec(&mut tx.inner).await? else {
                return Ok(TimelineChangesPage::default());
            };

            E::filter(E::fields().timeline_id().eq(timeline_id))
                .filter(E::fields().seq().gt(query.since))
                .order_by(E::fields().seq().asc())
                .limit(query.limit.with_lookahead())
                .exec(&mut tx.inner)
                .await?
                .into_iter()
                .map(|row| (row.seq, TimelineChange::try_from(row)))
                .collect_changes(&query, last_seq)
                .db()
        })
        .await
    }
}
