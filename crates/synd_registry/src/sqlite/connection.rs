use std::{path::Path, time::Duration};

use sqlx::{
    ConnectOptions as _,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};
use tracing::debug;

use super::{SqliteFeedRegistryDb, db2};
use crate::RegistryDbError;

pub(super) const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const SQLITE_MAX_CONNECTIONS: u32 = 1;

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

    /// Applies migrations before opening the registry for normal use.
    pub async fn migrate_and_open(path: &Path) -> Result<Self, RegistryDbError> {
        if path == Path::new(":memory:") {
            // Keep the database alive across migration and normal use.
            let db = Self::open(path).await?;
            let mut connection = db
                .pool
                .acquire()
                .await
                .map_err(RegistryDbError::retryable)?;
            Self::migrate_sqlx(&mut connection).await?;
            return Ok(db);
        }

        Self::migrate(path).await?;
        Self::open(path).await
    }

    /// Opens an existing database without applying migrations.
    pub async fn open(db_path: impl AsRef<Path>) -> Result<Self, RegistryDbError> {
        let db_path = db_path.as_ref();
        debug!(
            database = %db_path.display(),
            read_only = false,
            journal_mode = "wal",
            foreign_keys = true,
            busy_timeout_ms = SQLITE_BUSY_TIMEOUT.as_millis(),
            max_connections = SQLITE_MAX_CONNECTIONS,
            "Connecting to SQLite"
        );
        Self::connect(Self::file_options(db_path)).await
    }

    pub(super) fn file_options(path: &Path) -> SqliteConnectOptions {
        SqliteConnectOptions::new()
            .filename(path)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(SQLITE_BUSY_TIMEOUT)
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
        let db2 = db2::Db::open(&database).await?;
        debug!(database = %database.display(), "Connected to SQLite");
        Ok(Self { pool, db2 })
    }
}
