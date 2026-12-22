use std::{path::Path, time::Instant};

use rusqlite::{Connection, ErrorCode, OpenFlags};
use sqlx::{ConnectOptions as _, SqliteConnection, migrate::MigrateError};
use thiserror::Error;
use tokio::task;
use tracing::{debug, info};

use super::SqliteFeedRegistryDb;
use crate::RegistryDbError;

#[derive(Debug, Error)]
pub(super) enum MigrationError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Inspect(#[from] rusqlite::Error),
    #[error(transparent)]
    Task(#[from] task::JoinError),
    #[error("non-empty database has no recognized migration history")]
    UnknownSchema,
    #[error("database has both SQLx and Toasty migration histories")]
    ConflictingHistories,
    #[error("Toasty schema migrations are not yet supported")]
    ToastyUnsupported,
    #[error(transparent)]
    Connect(#[from] sqlx::Error),
    #[error(transparent)]
    Sqlx(#[from] MigrateError),
}

impl From<MigrationError> for RegistryDbError {
    fn from(error: MigrationError) -> Self {
        match &error {
            MigrationError::Connect(_) => Self::retryable(error),
            MigrationError::Inspect(err)
                if matches!(
                    err.sqlite_error_code(),
                    Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
                ) =>
            {
                Self::retryable(error)
            }
            _ => Self::permanent(error),
        }
    }
}

/// Migration history observed before opening the database for writes.
enum MigrationState {
    Empty,
    Sqlx,
    Toasty,
}

impl MigrationState {
    async fn detect(path: &Path) -> Result<Self, MigrationError> {
        let path = path.to_owned();
        task::spawn_blocking(move || {
            if !path.try_exists()? {
                return Ok(Self::Empty);
            }

            let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let (empty, sqlx, toasty) = db.query_row(
                "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema),
                        EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = '_sqlx_migrations'),
                        EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = '__toasty_migrations')",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            Self::classify(empty, sqlx, toasty)
        })
        .await?
    }

    fn classify(empty: bool, sqlx: bool, toasty: bool) -> Result<Self, MigrationError> {
        match (sqlx, toasty) {
            (false, false) if empty => Ok(Self::Empty),
            (false, false) => Err(MigrationError::UnknownSchema),
            (true, false) => Ok(Self::Sqlx),
            (false, true) => Ok(Self::Toasty),
            (true, true) => Err(MigrationError::ConflictingHistories),
        }
    }
}

impl SqliteFeedRegistryDb {
    pub(super) async fn migrate(path: &Path) -> Result<(), MigrationError> {
        // Keep SQLx startup until the initial Toasty schema and import are available.
        let options = match MigrationState::detect(path).await? {
            MigrationState::Empty => Self::file_options(path).create_if_missing(true),
            MigrationState::Sqlx => Self::file_options(path),
            MigrationState::Toasty => return Err(MigrationError::ToastyUnsupported),
        };
        let mut connection = options.connect().await?;
        Self::migrate_sqlx(&mut connection).await
    }

    pub(super) async fn migrate_sqlx(
        connection: &mut SqliteConnection,
    ) -> Result<(), MigrationError> {
        let migrator = sqlx::migrate!("./migrations");
        let schema_version = migrator
            .migrations
            .last()
            .map_or(0, |migration| migration.version);
        let started_at = Instant::now();
        debug!(schema_version, "Running SQLite migrations");
        migrator.run(connection).await?;
        info!(
            schema_version,
            duration_ms = started_at.elapsed().as_millis(),
            "SQLite database ready"
        );
        Ok(())
    }
}
