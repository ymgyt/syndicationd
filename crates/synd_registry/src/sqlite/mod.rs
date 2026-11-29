#![allow(clippy::needless_raw_string_hashes)]

use sqlx::{Sqlite, SqlitePool, Transaction};
use synd_feed::entry::EntryId;
use toasty::Db;

use self::{
    error::{IntoDbResult, SqliteResult},
    pagination::PageSizeExt,
};
use crate::{
    RegistryDbError, RegistryDbResult, SubscriberId, Subscription,
    db::{
        CommitTx, FeedRegistryDb,
        model::{self, AsDb},
    },
    entry::SubscribedEntry,
    query::{Subscriptions, SubscriptionsQuery, TimelinesQuery},
    subscription::query::SubscriptionIteratorExt,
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

    async fn get_entry(
        &self,
        subscriber_id: &SubscriberId,
        entry_id: &EntryId,
    ) -> RegistryDbResult<Option<SubscribedEntry>> {
        type E = model::SubscribedEntryView;

        E::filter_by_subscriber_id_and_entry_id(subscriber_id.as_db(), entry_id.as_db())
            .first()
            .exec(&mut self.toasty.clone())
            .await?
            .map(SubscribedEntry::try_from)
            .transpose()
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
            .collect_page(query.first)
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
