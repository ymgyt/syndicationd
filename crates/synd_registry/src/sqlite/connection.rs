use std::{
    path::Path,
    time::{Duration, Instant},
};

use sqlx::{
    ConnectOptions as _,
    migrate::MigrateError as SqlxMigrateError,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};
use thiserror::Error;
use toasty::{Db, Transaction, models};
use toasty_driver_sqlite::Sqlite as ToastySqlite;
use tracing::{debug, info};

use super::SqliteFeedRegistryDb;
use crate::{
    RegistryDbError, RegistryDbResult,
    db::model::{
        CrawlState, CrawlTarget, Entry, EventJournalEntry, Feed, FeedEntry, FeedSnapshot,
        FeedSubscription, Timeline,
        view::{FeedSubscriptionView, TimelineEntryChangeView, TimelineEntryView},
    },
};

const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const SQLITE_MAX_CONNECTIONS: u32 = 1;

/// Error returned while migrating a `SQLite` database.
#[derive(Debug, Error)]
pub enum MigrationError {
    #[error(transparent)]
    Sqlx(#[from] SqlxMigrateError),
}

#[derive(Clone, Copy)]
enum FileMode {
    Existing,
    CreateIfMissing,
}

pub(super) trait ToastyDbExt {
    async fn with_tx<T>(
        &self,
        operation: impl AsyncFnOnce(&mut Transaction<'_>) -> RegistryDbResult<T>,
    ) -> RegistryDbResult<T>;
}

impl ToastyDbExt for Db {
    async fn with_tx<T>(
        &self,
        operation: impl AsyncFnOnce(&mut Transaction<'_>) -> RegistryDbResult<T>,
    ) -> RegistryDbResult<T> {
        let mut db = self.clone();
        let mut tx = db.transaction().await?;
        let result = operation(&mut tx).await?;
        tx.commit().await?;
        Ok(result)
    }
}

impl SqliteFeedRegistryDb {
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

    pub async fn open(db_path: impl AsRef<Path>) -> Result<Self, RegistryDbError> {
        Self::open_file(db_path, FileMode::Existing).await
    }

    pub async fn create_or_open(db_path: impl AsRef<Path>) -> Result<Self, RegistryDbError> {
        Self::open_file(db_path, FileMode::CreateIfMissing).await
    }

    pub async fn migrate(&self) -> Result<(), MigrationError> {
        let migrator = sqlx::migrate!("./migrations");
        let schema_version = migrator
            .migrations
            .last()
            .map_or(0, |migration| migration.version);
        let started_at = Instant::now();
        debug!(schema_version, "Running SQLite migrations");
        migrator.run(&self.pool).await?;
        info!(
            schema_version,
            duration_ms = started_at.elapsed().as_millis(),
            "SQLite database ready"
        );

        Ok(())
    }

    async fn open_file(db_path: impl AsRef<Path>, mode: FileMode) -> Result<Self, RegistryDbError> {
        let db_path = db_path.as_ref();
        debug!(
            database = %db_path.display(),
            read_only = false,
            create_if_missing = matches!(mode, FileMode::CreateIfMissing),
            journal_mode = "wal",
            foreign_keys = true,
            busy_timeout_ms = SQLITE_BUSY_TIMEOUT.as_millis(),
            max_connections = SQLITE_MAX_CONNECTIONS,
            "Connecting to SQLite"
        );
        let opts = Self::file_options(db_path, mode);
        Self::connect(opts).await
    }

    fn file_options(db_path: impl AsRef<Path>, mode: FileMode) -> SqliteConnectOptions {
        Self::common_options(
            SqliteConnectOptions::new()
                .filename(db_path)
                .create_if_missing(matches!(mode, FileMode::CreateIfMissing))
                .journal_mode(SqliteJournalMode::Wal),
        )
    }

    fn common_options(opts: SqliteConnectOptions) -> SqliteConnectOptions {
        opts.foreign_keys(true).busy_timeout(SQLITE_BUSY_TIMEOUT)
    }

    async fn connect(opts: SqliteConnectOptions) -> Result<Self, RegistryDbError> {
        // Anonymous in-memory databases are private to one connection. Give both
        // drivers the same named in-memory database for the lifetime of this handle.
        let opts = if opts.get_filename() == Path::new(":memory:") {
            opts.filename(format!(
                "file:synd-{}?mode=memory&cache=shared",
                uuid::Uuid::new_v4()
            ))
        } else {
            opts
        };
        let database = opts.get_filename().to_owned();
        let pool = SqlitePoolOptions::new()
            .max_connections(SQLITE_MAX_CONNECTIONS)
            .connect_with(opts)
            .await
            .map_err(RegistryDbError::retryable)?;
        let toasty = Db::builder()
            .models(models!(
                Feed,
                CrawlTarget,
                CrawlState,
                FeedSnapshot,
                FeedEntry,
                Entry,
                EventJournalEntry,
                FeedSubscription,
                FeedSubscriptionView,
                Timeline,
                TimelineEntryView,
                TimelineEntryChangeView
            ))
            .max_pool_size(1)
            .build(ToastySqlite::open(&database).busy_timeout(SQLITE_BUSY_TIMEOUT))
            .await?;
        debug!(database = %database.display(), "Connected to SQLite");
        Ok(Self { pool, toasty })
    }
}
