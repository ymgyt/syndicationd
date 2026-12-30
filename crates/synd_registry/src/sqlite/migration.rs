use std::{path::Path, time::Instant};

use jiff::Timestamp;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use sqlx::{
    ConnectOptions as _, Connection as _, QueryBuilder, Sqlite, SqliteConnection,
    migrate::{MigrateError, Migrator},
};
use thiserror::Error;
use tokio::task;
use tracing::{debug, info};

use super::Db;
use crate::{CrawlRequestId, FeedId, RegistryDbError};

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

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

struct SqlxMigration {
    version: i64,
    success: bool,
    checksum: Vec<u8>,
}

/// Migration history observed before opening the database for writes.
enum MigrationState {
    Empty,
    V0_4_0,
    OtherSqlx,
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
            let mut history = Vec::new();
            if sqlx && !toasty {
                let mut statement = db.prepare(
                    "SELECT version, success, checksum FROM _sqlx_migrations ORDER BY version",
                )?;
                history = statement.query_map([], |row| {
                    Ok(SqlxMigration {
                        version: row.get(0)?,
                        success: row.get::<_, i64>(1)? == 1,
                        checksum: row.get(2)?,
                    })
                })?.collect::<Result<_, _>>()?;
            }
            Self::classify(empty, sqlx.then_some(&history), toasty)
        })
        .await?
    }

    fn classify(
        empty: bool,
        sqlx: Option<&[SqlxMigration]>,
        toasty: bool,
    ) -> Result<Self, MigrationError> {
        match (sqlx, toasty) {
            (None, false) if empty => Ok(Self::Empty),
            (None, false) => Err(MigrationError::UnknownSchema),
            (None, true) => Ok(Self::Toasty),
            (Some(_), true) => Err(MigrationError::ConflictingHistories),
            (Some(history), false) => {
                let expected = MIGRATOR.iter().take_while(|m| m.version <= 5);
                if history
                    .iter()
                    .map(|m| (m.version, m.success, m.checksum.as_slice()))
                    .eq(expected.map(|m| (m.version, true, m.checksum.as_ref())))
                {
                    Ok(Self::V0_4_0)
                } else {
                    Ok(Self::OtherSqlx)
                }
            }
        }
    }
}

impl Db {
    pub(super) async fn migrate(path: &Path) -> Result<(), MigrationError> {
        // Keep SQLx startup until the initial Toasty schema and import are available.
        let options = match MigrationState::detect(path).await? {
            MigrationState::Empty => Self::file_options(path).create_if_missing(true),
            MigrationState::V0_4_0 | MigrationState::OtherSqlx => Self::file_options(path),
            MigrationState::Toasty => return Err(MigrationError::ToastyUnsupported),
        };
        let mut connection = options.connect().await?;
        Self::migrate_sqlx(&mut connection).await
    }

    pub(super) async fn migrate_sqlx(
        connection: &mut SqliteConnection,
    ) -> Result<(), MigrationError> {
        let schema_version = MIGRATOR
            .migrations
            .last()
            .map_or(0, |migration| migration.version);
        let started_at = Instant::now();
        debug!(schema_version, "Running SQLite migrations");
        // Until the Toasty migration, use run_direct to avoid the Acquire lifetime
        // bounds that prevent the daemon future from satisfying Send.
        MIGRATOR.run_direct(Some(17), connection, false).await?;
        // Prepare the temporary mappings under the same writer lock as their migrations.
        let mut tx = connection.begin_with("BEGIN IMMEDIATE").await?;
        if !Self::migration_applied(&mut tx, 18).await? {
            Self::prepare_pending_crawls(&mut tx).await?;
        }
        MIGRATOR.run_direct(Some(20), &mut *tx, false).await?;
        if !Self::migration_applied(&mut tx, 21).await? {
            Self::prepare_feed_ids(&mut tx).await?;
            MIGRATOR.run_direct(Some(21), &mut *tx, false).await?;
        }
        tx.commit().await?;
        MIGRATOR.run_direct(None, connection, false).await?;
        info!(
            schema_version,
            duration_ms = started_at.elapsed().as_millis(),
            "SQLite database ready"
        );
        Ok(())
    }

    async fn migration_applied(
        connection: &mut SqliteConnection,
        version: i64,
    ) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM _sqlx_migrations WHERE version = ?)")
            .bind(version)
            .fetch_one(connection)
            .await
    }

    async fn prepare_pending_crawls(connection: &mut SqliteConnection) -> Result<(), sqlx::Error> {
        sqlx::query("CREATE TEMP TABLE pending_crawls (feed_pk INTEGER PRIMARY KEY, id BLOB NOT NULL, requested_at INTEGER NOT NULL)")
            .execute(&mut *connection).await?;
        let pending = sqlx::query_as::<_, (i64, String)>(
            "SELECT feed_pk, manual_requested_at FROM crawl_target WHERE manual_requested_at IS NOT NULL",
        ).fetch_all(&mut *connection).await?;
        for (feed_pk, requested_at) in pending {
            sqlx::query(
                "INSERT INTO temp.pending_crawls (feed_pk, id, requested_at) VALUES (?, ?, ?)",
            )
            .bind(feed_pk)
            .bind(CrawlRequestId::generate().as_uuid())
            .bind(
                requested_at
                    .parse::<Timestamp>()
                    .map_err(|err| sqlx::Error::Decode(err.into()))?
                    .as_microsecond(),
            )
            .execute(&mut *connection)
            .await?;
        }
        Ok(())
    }

    async fn prepare_feed_ids(connection: &mut SqliteConnection) -> Result<(), sqlx::Error> {
        sqlx::query("CREATE TEMP TABLE feed_ids (pk INTEGER PRIMARY KEY, id BLOB NOT NULL)")
            .execute(&mut *connection)
            .await?;
        let keys = sqlx::query_scalar::<_, i64>("SELECT pk FROM feed")
            .fetch_all(&mut *connection)
            .await?;
        for batch in keys.chunks(500) {
            let mut insert = QueryBuilder::<Sqlite>::new("INSERT INTO temp.feed_ids (pk, id) ");
            insert.push_values(batch, |mut row, pk| {
                row.push_bind(*pk).push_bind(FeedId::generate().as_uuid());
            });
            insert.build().execute(&mut *connection).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    #[tokio::test]
    async fn migrates_pending_requests_once() -> anyhow::Result<()> {
        let mut db = SqliteConnection::connect(":memory:").await?;
        MIGRATOR.run_to(17, &mut db).await?;
        sqlx::raw_sql(
            "INSERT INTO feed (pk, url) VALUES (1, 'https://example.org/a'), (2, 'https://example.org/b');
             INSERT INTO crawl_target (feed_pk, state, manual_requested_at) VALUES
                 (1, 'inactive', '2026-12-29T01:02:03.456789+00:00'), (2, 'inactive', NULL);",
        ).execute(&mut db).await?;

        Db::migrate_sqlx(&mut db).await?;
        let pending = sqlx::query_as::<_, (Uuid, String, i64)>(
            "SELECT id, url, requested_at FROM crawl_request",
        )
        .fetch_all(&mut db)
        .await?;
        assert_eq!(pending.len(), 1);
        let (id, url, requested_at) = &pending[0];
        assert_eq!(id.get_version_num(), 7);
        assert_eq!(url, "https://example.org/a");
        let original: Timestamp = "2026-12-29T01:02:03.456789Z".parse()?;
        assert_eq!(*requested_at, original.as_microsecond());

        Db::migrate_sqlx(&mut db).await?;
        let ids = sqlx::query_scalar::<_, Uuid>("SELECT id FROM crawl_request")
            .fetch_all(&mut db)
            .await?;
        assert_eq!(ids, [*id]);
        Ok(())
    }
}
