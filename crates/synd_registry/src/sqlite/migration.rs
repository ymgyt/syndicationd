use std::path::Path;

use rusqlite::{Connection, ErrorCode, OpenFlags};
use thiserror::Error;
use toasty::{embed_migrations, migration::MigrationSet};
use tokio::task;
use tracing::info;

use super::Db;
use crate::RegistryDbError;

mod legacy;

#[derive(Debug, Error)]
enum MigrationError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Timestamp(#[from] jiff::Error),
    #[error(transparent)]
    Inspect(#[from] rusqlite::Error),
    #[error(transparent)]
    Task(#[from] task::JoinError),
    #[error("non-empty database has no recognized migration history")]
    UnknownSchema,
    #[error("database has both SQLx and Toasty migration histories")]
    ConflictingHistories,
    #[error("importing a v0.4.0 SQLx database is not yet supported")]
    ImportRequired,
    #[error("unsupported SQLx migration history")]
    UnsupportedSqlx,
    #[error("cannot import a v0.4.0 database with multiple subscribers")]
    MultipleSubscribers,
}

impl From<MigrationError> for RegistryDbError {
    fn from(error: MigrationError) -> Self {
        match &error {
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

const MIGRATIONS: MigrationSet = embed_migrations!("db");

/// Migration history observed before opening the database for writes.
enum MigrationState {
    Empty,
    V0_4_0,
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
            match (sqlx, toasty) {
                (false, false) if empty => Ok(Self::Empty),
                (false, false) => Err(MigrationError::UnknownSchema),
                (true, true) => Err(MigrationError::ConflictingHistories),
                (false, true) => Ok(Self::Toasty),
                (true, false) => Self::detect_legacy(&db),
            }
        })
        .await?
    }
}

impl Db {
    /// Applies pending Toasty migrations before any registry worker starts.
    pub async fn migrate_and_open(path: &Path) -> Result<Self, RegistryDbError> {
        match MigrationState::detect(path).await? {
            MigrationState::Empty | MigrationState::Toasty => {}
            MigrationState::V0_4_0 => return Err(MigrationError::ImportRequired.into()),
        }

        let db = Self::connect(path).await?;
        let report = MIGRATIONS.apply(&db.inner).await?;
        info!(
            applied = report.applied(),
            skipped = report.skipped(),
            "SQLite database ready"
        );
        Ok(db)
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use tempfile::tempdir;

    use super::{Db, MIGRATIONS};

    #[tokio::test]
    async fn applies_migrations_once_across_restarts() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        drop(Db::migrate_and_open(&path).await?);
        {
            let db = Connection::open(&path)?;
            db.execute(
                "INSERT INTO event_cursor (processor, position) VALUES ('test', 42)",
                [],
            )?;
        }
        drop(Db::migrate_and_open(&path).await?);

        let db = Connection::open(&path)?;
        let count: i64 = db.query_row("SELECT count(*) FROM __toasty_migrations", [], |row| {
            row.get(0)
        })?;
        assert_eq!(usize::try_from(count)?, MIGRATIONS.migrations().len());
        let position: i64 = db.query_row(
            "SELECT position FROM event_cursor WHERE processor = 'test'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(position, 42);
        Ok(())
    }
}
