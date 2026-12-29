use std::{path::Path, time::Duration};

use sqlx::{
    ConnectOptions as _,
    sqlite::{SqliteConnectOptions, SqliteJournalMode},
};
use toasty::models;
use toasty_driver_sqlite::{JournalMode, Sqlite};
use tracing::debug;
use uuid::Uuid;

use super::Db;
use crate::{RegistryDbError, RegistryDbResult};

const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const SQLITE_MAX_CONNECTIONS: usize = 1;

impl Db {
    /// Checks that an existing database has a readable SQLite schema.
    pub async fn check_readable(path: &Path) -> Result<(), RegistryDbError> {
        let mut connection = SqliteConnectOptions::new()
            .filename(path)
            .read_only(true)
            .connect()
            .await
            .map_err(RegistryDbError::retryable)?;
        sqlx::query("PRAGMA schema_version")
            .fetch_one(&mut connection)
            .await
            .map_err(RegistryDbError::retryable)?;
        Ok(())
    }

    /// Applies migrations before opening the registry for normal use.
    pub async fn migrate_and_open(path: &Path) -> Result<Self, RegistryDbError> {
        if path == Path::new(":memory:") {
            // Keep the named database alive until Toasty has opened its first connection.
            let name = format!("file:synd-{}?mode=memory&cache=shared", Uuid::new_v4());
            let path = Path::new(&name);
            let mut connection = Self::file_options(path)
                .connect()
                .await
                .map_err(RegistryDbError::retryable)?;
            Self::migrate_sqlx(&mut connection).await?;
            return Self::connect(path).await;
        }

        Self::migrate(path).await?;
        Self::connect(path).await
    }

    pub(super) fn file_options(path: &Path) -> SqliteConnectOptions {
        SqliteConnectOptions::new()
            .filename(path)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(SQLITE_BUSY_TIMEOUT)
    }

    async fn connect(path: &Path) -> RegistryDbResult<Self> {
        use super::model::{
            Blob, CrawlJobCrawlRequest, CrawlRequest, CrawlResult, CrawlState, CrawlTarget, Entry,
            EventCursor, EventJournal, Feed, FeedEntry, FeedSnapshot, FeedSubscription,
            SubscriptionRequest, SubscriptionRequestCrawl, Timeline, TimelineEntry,
            view::{FeedSubscriptionView, TimelineEntryChangeView, TimelineEntryView},
        };
        debug!(database = %path.display(), "Connecting to SQLite");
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
            .max_pool_size(SQLITE_MAX_CONNECTIONS)
            .build(
                Sqlite::open(path)
                    .journal_mode(JournalMode::Wal)
                    .busy_timeout(SQLITE_BUSY_TIMEOUT),
            )
            .await?;
        Ok(Self { inner })
    }
}
