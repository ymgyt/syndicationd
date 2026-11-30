#![allow(clippy::needless_raw_string_hashes)]

use std::collections::{BTreeSet, HashMap};

use sqlx::{Sqlite, SqlitePool, Transaction};
use synd_feed::types::{FeedMeta, FeedUrl};
use toasty::Db;

use self::{
    connection::ToastyDbExt,
    error::{IntoDbResult, SqliteResult},
    pagination::PageSizeExt,
};
use crate::{
    RegistryDbError, RegistryDbResult, SubscriberId, Subscription,
    crawl::{
        due::CrawlDueInput,
        state::{CrawlState, LastCrawlResult},
    },
    db::{
        CommitTx, FeedRegistryDb,
        model::{self, AsDb},
    },
    query::{
        FeedEntriesPage, PageIteratorExt, Subscriptions, SubscriptionsQuery, TimelineChange,
        TimelineChangeIteratorExt, TimelineChangesPage, TimelineChangesQuery, TimelineEntriesPage,
        TimelineEntriesQuery, TimelineEntry, TimelinesQuery,
    },
    timeline::{Timeline, TimelineId},
};

mod blob;
mod codec;
mod compression;
mod connection;
mod crawl;
mod entry;
mod error;
mod feed;
mod journal;
mod pagination;
mod subscription;
mod timeline;

pub use connection::MigrationError;
pub(crate) use error::ToastyErrorExt;

/// SQLite-backed registry database handle.
#[derive(Clone)]
pub struct SqliteFeedRegistryDb {
    pool: SqlitePool,
    pub(crate) toasty: Db,
}

/// `SQLite` transaction used to atomically update registry state and event progress.
pub struct SqliteRegistryTx<'a> {
    tx: Transaction<'a, Sqlite>,
}

impl FeedRegistryDb for SqliteFeedRegistryDb {
    type Tx<'a> = SqliteRegistryTx<'a>;

    async fn begin(&self) -> Result<Self::Tx<'_>, RegistryDbError> {
        let tx = self
            .pool
            .begin()
            .await
            .map_err(RegistryDbError::retryable)?;
        Ok(SqliteRegistryTx { tx })
    }

    async fn load_crawl_state(&self, feed_url: &FeedUrl) -> RegistryDbResult<Option<CrawlState>> {
        model::Feed::filter_by_url(model::FeedUrl::from(feed_url))
            .crawl_state()
            .first()
            .exec(&mut self.toasty.clone())
            .await?
            .map(CrawlState::try_from)
            .transpose()
    }

    async fn list_crawl_due_inputs(&self) -> RegistryDbResult<Vec<CrawlDueInput>> {
        type F = model::Feed;

        let query = F::filter(F::fields().target().state().is_active())
            .include(F::fields().target())
            .include(F::fields().crawl_state())
            .order_by(F::fields().url().asc())
            .paginate(1_000);

        self.toasty
            .with_tx(async |tx| {
                let mut inputs = Vec::new();
                let mut page = query.exec(tx).await?;
                loop {
                    for feed in page.items.drain(..) {
                        inputs.push(CrawlDueInput::try_from(feed)?);
                    }
                    let Some(next) = page.next(tx).await? else {
                        return Ok(inputs);
                    };
                    page = next;
                }
            })
            .await
    }

    async fn list_subscriptions(
        &self,
        query: SubscriptionsQuery,
    ) -> RegistryDbResult<Subscriptions> {
        type S = model::view::FeedSubscriptionView;

        S::filter_by_subscriber_id(query.subscriber_id.as_str())
            .filter(S::after_url(query.after.as_ref()))
            .order_by(S::fields().feed_url().asc())
            .limit(query.first.with_lookahead())
            .exec(&mut self.toasty.clone())
            .await?
            .into_iter()
            .map(Subscription::try_from)
            .collect_page(query.first, |sub| sub.feed_url.clone())
    }

    async fn list_last_crawl_results(
        &self,
        feed_urls: &[FeedUrl],
    ) -> RegistryDbResult<HashMap<FeedUrl, LastCrawlResult>> {
        if feed_urls.is_empty() {
            return Ok(HashMap::new());
        }
        self.toasty
            .with_tx(async |tx| {
                let mut results = HashMap::new();
                for urls in feed_urls.chunks(1_000) {
                    model::Feed::for_urls(urls)
                        .crawl_state()
                        .exec(tx)
                        .await?
                        .into_iter()
                        .try_for_each(|row| -> RegistryDbResult<()> {
                            let last = LastCrawlResult::try_from(&row)?;
                            let url = FeedUrl::try_from(row.feed.url)
                                .map_err(RegistryDbError::permanent)?;
                            results.insert(url, last);
                            Ok(())
                        })?;
                }
                Ok(results)
            })
            .await
    }

    async fn list_feed_metadata(
        &self,
        feed_urls: &[FeedUrl],
    ) -> RegistryDbResult<HashMap<FeedUrl, FeedMeta>> {
        if feed_urls.is_empty() {
            return Ok(HashMap::new());
        }
        self.toasty
            .with_tx(async |tx| {
                let mut metadata = HashMap::new();
                for urls in feed_urls.chunks(1_000) {
                    let feeds = model::Feed::for_urls(urls)
                        .include(model::Feed::fields().snapshot())
                        .exec(tx)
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

    async fn list_feed_entries(
        &self,
        feed_urls: &[FeedUrl],
        limit_per_feed: usize,
    ) -> RegistryDbResult<HashMap<FeedUrl, FeedEntriesPage>> {
        if feed_urls.is_empty() {
            return Ok(HashMap::new());
        }
        self.toasty
            .with_tx(async |tx| {
                let mut pages = HashMap::new();
                for url in BTreeSet::from_iter(feed_urls) {
                    let rows = model::Feed::entries_for_url(url, limit_per_feed.with_lookahead())
                        .exec(tx)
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

    async fn list_timelines(&self, query: TimelinesQuery) -> RegistryDbResult<Vec<Timeline>> {
        type T = model::Timeline;

        Ok(T::filter_by_subscriber_id(query.subscriber_id.as_db())
            .order_by(T::fields().name().asc())
            .exec(&mut self.toasty.clone())
            .await?
            .into_iter()
            .map(Timeline::from)
            .collect())
    }

    async fn load_timeline(
        &self,
        subscriber_id: &SubscriberId,
        timeline_id: TimelineId,
    ) -> RegistryDbResult<Option<Timeline>> {
        let timeline =
            model::Timeline::by_id_for_subscriber(timeline_id.as_db(), subscriber_id.as_db())
                .first()
                .exec(&mut self.toasty.clone())
                .await?;
        Ok(timeline.map(Timeline::from))
    }

    async fn list_timeline_entries(
        &self,
        query: TimelineEntriesQuery,
    ) -> RegistryDbResult<TimelineEntriesPage> {
        type E = model::view::TimelineEntryView;

        E::filter(E::on_timeline(
            query.timeline_id.as_db(),
            query.subscriber_id.as_db(),
        ))
        .filter(E::in_time_range(query.since, query.until))
        .filter(E::after_cursor(query.after.as_ref()))
        .order_by(E::fields().order_time().desc())
        .order_by(E::fields().entry_id().desc())
        .limit(query.first.with_lookahead())
        .exec(&mut self.toasty.clone())
        .await?
        .into_iter()
        .map(TimelineEntry::try_from)
        .collect_page(query.first, |entry| entry.cursor.clone())
    }

    async fn list_timeline_changes(
        &self,
        query: TimelineChangesQuery,
    ) -> RegistryDbResult<TimelineChangesPage> {
        type T = model::Timeline;
        type E = model::view::TimelineEntryChangeView;

        self.toasty
            .with_tx(async |tx| {
                let timeline_id = query.timeline_id.as_db();
                let Some(last_seq) = T::last_seq_for(timeline_id, query.subscriber_id.as_db())
                    .exec(tx)
                    .await?
                else {
                    return Ok(TimelineChangesPage::default());
                };

                E::filter(E::fields().timeline_id().eq(timeline_id))
                    .filter(E::fields().seq().gt(query.since))
                    .order_by(E::fields().seq().asc())
                    .limit(query.limit.with_lookahead())
                    .exec(tx)
                    .await?
                    .into_iter()
                    .map(|row| (row.seq, TimelineChange::try_from(row)))
                    .collect_changes(&query, last_seq)
                    .db()
            })
            .await
    }
}

impl CommitTx for SqliteRegistryTx<'_> {
    async fn commit(self) -> RegistryDbResult<()> {
        commit_tx(self.tx).await.db()
    }
}

async fn commit_tx(tx: Transaction<'_, Sqlite>) -> SqliteResult<()> {
    tx.commit().await?;
    Ok(())
}
