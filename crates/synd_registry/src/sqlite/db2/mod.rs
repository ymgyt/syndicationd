use std::path::Path;

use chrono::{DateTime, Utc};
use toasty::{Json, models};
use toasty_core::driver::operation::TransactionMode;
use toasty_driver_sqlite::Sqlite as ToastySqlite;

use self::model::{AsDb, EventJournal, db_timestamp};
use super::connection::{SQLITE_BUSY_TIMEOUT, SQLITE_MAX_CONNECTIONS};
use crate::{
    FeedRegistryError, RegistryDbError, RegistryDbResult,
    event::{Event, RecordedEvents},
    timeline::{Timeline, TimelineId},
};

mod blob;
mod crawl_request;
mod crawl_result;
mod crawl_state;
mod crawl_target;
mod error;
mod feed;
mod journal;
mod model;
mod query;
mod subscription;
mod timeline;

// Bound the number of SQLite bind parameters per statement.
const CHUNK_SIZE: usize = 500;

/// Registry operations backed by the shared Toasty connection pool.
#[derive(Clone)]
pub(crate) struct Db {
    inner: toasty::Db,
}

impl Db {
    pub(super) async fn open(database: &Path) -> RegistryDbResult<Self> {
        use model::{
            Blob, CrawlJobCrawlRequest, CrawlRequest, CrawlResult, CrawlState, CrawlTarget, Entry,
            EventCursor, Feed, FeedEntry, FeedSnapshot, FeedSubscription, SubscriptionRequest,
            SubscriptionRequestCrawl, Timeline, TimelineEntry,
            view::{FeedSubscriptionView, TimelineEntryChangeView, TimelineEntryView},
        };
        let inner = toasty::Db::builder()
            .models(models!(
                Blob,
                CrawlJobCrawlRequest,
                CrawlRequest,
                CrawlResult,
                Feed,
                CrawlTarget,
                CrawlState,
                FeedSnapshot,
                FeedEntry,
                Entry,
                EventJournal,
                EventCursor,
                FeedSubscription,
                SubscriptionRequest,
                SubscriptionRequestCrawl,
                FeedSubscriptionView,
                Timeline,
                TimelineEntry,
                TimelineEntryView,
                TimelineEntryChangeView
            ))
            .max_pool_size(SQLITE_MAX_CONNECTIONS as usize)
            .build(ToastySqlite::open(database).busy_timeout(SQLITE_BUSY_TIMEOUT))
            .await?;
        Ok(Self { inner })
    }

    pub(crate) async fn with_read_tx<T, E>(
        &self,
        operation: impl AsyncFnOnce(&mut Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<RegistryDbError>,
    {
        self.run_tx(TransactionMode::Default, operation).await
    }

    // A command may write after reading. Reserve the writer before taking its WAL snapshot.
    pub(crate) async fn with_write_tx<T, E>(
        &self,
        operation: impl AsyncFnOnce(&mut Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<RegistryDbError>,
    {
        self.run_tx(TransactionMode::Immediate, operation).await
    }

    async fn run_tx<T, E>(
        &self,
        mode: TransactionMode,
        operation: impl AsyncFnOnce(&mut Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<RegistryDbError>,
    {
        let mut db = self.inner.clone();
        let mut tx = Transaction {
            inner: db
                .transaction_builder()
                .mode(mode)
                .begin()
                .await
                .map_err(RegistryDbError::from)?,
        };
        let result = operation(&mut tx).await?;
        tx.inner.commit().await.map_err(RegistryDbError::from)?;
        Ok(result)
    }
}

/// Registry operations that share a single Toasty transaction.
pub(crate) struct Transaction<'db> {
    inner: toasty::Transaction<'db>,
}

impl Transaction<'_> {
    /// Roll back one input if the journal worker skips it and commits the rest of the batch.
    pub(crate) async fn with_savepoint<T, E>(
        &mut self,
        operation: impl AsyncFnOnce(&mut Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<RegistryDbError>,
    {
        let mut tx = Transaction {
            inner: self
                .inner
                .transaction()
                .await
                .map_err(RegistryDbError::from)?,
        };
        let result = operation(&mut tx).await?;
        tx.inner.commit().await.map_err(RegistryDbError::from)?;
        Ok(result)
    }

    pub(crate) async fn find_timeline(
        &mut self,
        id: TimelineId,
    ) -> RegistryDbResult<Option<Timeline>> {
        model::Timeline::find(&mut self.inner, id).await
    }

    pub(crate) async fn insert_timeline(
        &mut self,
        timeline: &Timeline,
    ) -> Result<(), FeedRegistryError> {
        model::Timeline::create()
            .id(timeline.id.as_db())
            .subscriber_id(timeline.subscriber_id.as_db())
            .name(timeline.name.as_db())
            .filter_expression(timeline.filter.expression.as_str())
            .last_seq(timeline.last_seq)
            .deleted_at(timeline.deleted_at.map(db_timestamp).transpose()?)
            .exec(&mut self.inner)
            .await
            .map_err(|err| FeedRegistryError::from_timeline_write(err, &timeline.name))?;
        Ok(())
    }

    pub(crate) async fn save_timeline(
        &mut self,
        timeline: &Timeline,
    ) -> Result<(), FeedRegistryError> {
        model::Timeline::update_by_id(timeline.id.as_db())
            .name(timeline.name.as_db())
            .filter_expression(timeline.filter.expression.as_str())
            .deleted_at(timeline.deleted_at.map(db_timestamp).transpose()?)
            .exec(&mut self.inner)
            .await
            .map_err(|err| FeedRegistryError::from_timeline_write(err, &timeline.name))
    }

    pub(crate) async fn record_event(
        &mut self,
        event: impl Into<Event>,
        occurred_at: DateTime<Utc>,
    ) -> RegistryDbResult<RecordedEvents> {
        let event = event.into();
        let event_type = event.event_type();
        EventJournal::create()
            .event_type(Into::<&'static str>::into(event_type))
            .occurred_at(db_timestamp(occurred_at)?)
            .payload(Json(event))
            .exec(&mut self.inner)
            .await?;
        Ok(RecordedEvents::new(vec![event_type]))
    }
}
