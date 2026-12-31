use std::{
    path::{Path, PathBuf},
    slice,
};

use rusqlite::{Connection, ErrorCode, MAIN_DB, OpenFlags, backup::NO_PROGRESS};
use tempfile::{Builder, TempDir};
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
    #[error("legacy database changed during import")]
    SourceChanged,
    #[error("imported database has invalid foreign keys")]
    ForeignKeys,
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

static MIGRATIONS: MigrationSet = embed_migrations!("db");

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
    /// Check the SQLite schema without creating the file or running migrations.
    pub async fn check_readable(path: &Path) -> Result<(), RegistryDbError> {
        let path = path.to_owned();
        task::spawn_blocking(move || {
            let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            db.pragma_query_value(None, "schema_version", |_| Ok(()))
        })
        .await
        .map_err(MigrationError::from)?
        .map_err(MigrationError::from)?;
        Ok(())
    }

    /// Applies pending Toasty migrations before any registry worker starts.
    pub async fn migrate_and_open(path: &Path) -> Result<Self, RegistryDbError> {
        if matches!(MigrationState::detect(path).await?, MigrationState::V0_4_0) {
            Self::import_legacy(path).await?;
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

    async fn import_legacy(path: &Path) -> Result<(), RegistryDbError> {
        let dir = Builder::new()
            .prefix(".synd-import-")
            .tempdir_in(path.parent().unwrap_or(Path::new(".")))
            .map_err(MigrationError::from)?;
        let target = dir.path().join("synd.db");
        let db = Self::connect(&target).await?;
        // The importer always writes 0001, even after later migrations are added.
        let initial = MigrationSet::new(slice::from_ref(&MIGRATIONS.migrations()[0]));
        initial.apply(&db.inner).await?;

        let path = path.to_owned();
        let staged = task::spawn_blocking(move || StagedImport::copy(path, dir))
            .await
            .map_err(MigrationError::from)??;
        MIGRATIONS.apply(&db.inner).await?;
        drop(db);
        task::spawn_blocking(move || staged.install())
            .await
            .map_err(MigrationError::from)??;
        Ok(())
    }
}

/// Keep the original connection open so `data_version` is comparable across the import.
struct StagedImport {
    path: PathBuf,
    source: Connection,
    version: i64,
    dir: TempDir,
}

impl StagedImport {
    fn copy(path: PathBuf, dir: TempDir) -> Result<Self, MigrationError> {
        let mut source = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version = source.pragma_query_value(None, "data_version", |row| row.get(0))?;
        MigrationState::detect_legacy(&source)?;
        let mut target = Connection::open_with_flags(
            dir.path().join("synd.db"),
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        target.pragma_update(None, "foreign_keys", true)?;
        legacy::import::Import::run(&mut source, &mut target)?;
        Ok(Self {
            path,
            source,
            version,
            dir,
        })
    }

    fn install(self) -> Result<(), MigrationError> {
        let target = Connection::open_with_flags(
            self.dir.path().join("synd.db"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        if target.prepare("PRAGMA foreign_key_check")?.exists([])? {
            return Err(MigrationError::ForeignKeys);
        }
        let backup = Builder::new()
            .prefix("synd-v0.4.0-")
            .suffix(".db")
            .tempfile_in(self.path.parent().unwrap_or(Path::new(".")))?
            .into_temp_path();
        self.source.backup(MAIN_DB, &backup, NO_PROGRESS)?;
        let current: i64 = self
            .source
            .pragma_query_value(None, "data_version", |row| row.get(0))?;
        if current != self.version {
            return Err(MigrationError::SourceChanged);
        }
        let backup = backup.keep().map_err(|error| error.error)?;
        info!(backup = %backup.display(), "Backed up v0.4.0 database");
        // SQLite replaces the live contents transactionally, including any WAL pages.
        target.backup(MAIN_DB, &self.path, NO_PROGRESS)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use tempfile::tempdir;

    use super::{Db, MIGRATIONS};

    #[tokio::test]
    async fn checks_readability_without_creating_or_migrating() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        assert!(Db::check_readable(&path).await.is_err());
        assert!(!path.exists());
        Connection::open(&path)?.execute("CREATE TABLE example (id INTEGER)", [])?;
        let before = std::fs::read(&path)?;
        Db::check_readable(&path).await?;
        assert_eq!(std::fs::read(&path)?, before);
        std::fs::write(&path, b"invalid SQLite database")?;
        assert!(Db::check_readable(&path).await.is_err());
        Ok(())
    }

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
