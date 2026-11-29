#![allow(clippy::needless_raw_string_hashes)]

use sqlx::{Sqlite, SqlitePool, Transaction};
use toasty::Db;

use self::{
    connection::ToastyDbExt,
    error::{IntoDbResult, SqliteResult},
    pagination::PageSizeExt,
};
use crate::{
    RegistryDbError, RegistryDbResult, Subscription,
    db::{
        CommitTx, FeedRegistryDb,
        model::{self, AsDb},
    },
    query::{
        PageIteratorExt, Subscriptions, SubscriptionsQuery, TimelineChange,
        TimelineChangeIteratorExt, TimelineChangesPage, TimelineChangesQuery, TimelineEntriesPage,
        TimelineEntriesQuery, TimelineEntry, TimelinesQuery,
    },
    timeline::Timeline,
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
#[cfg(test)]
mod test_support;
mod timeline;

pub use connection::MigrationError;

/// SQLite-backed registry database handle.
#[derive(Clone)]
pub struct SqliteFeedRegistryDb {
    pool: SqlitePool,
    toasty: Db,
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

    async fn list_subscriptions(
        &self,
        query: SubscriptionsQuery,
    ) -> RegistryDbResult<Subscriptions> {
        type S = model::FeedSubscriptionView;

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

    async fn list_timeline_entries(
        &self,
        query: TimelineEntriesQuery,
    ) -> RegistryDbResult<TimelineEntriesPage> {
        type E = model::TimelineEntryView;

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
        .collect_validated_page(query.first, |entry| entry.cursor.clone())
    }

    async fn list_timeline_changes(
        &self,
        query: TimelineChangesQuery,
    ) -> RegistryDbResult<TimelineChangesPage> {
        type T = model::Timeline;
        type E = model::TimelineEntryChangeView;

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
