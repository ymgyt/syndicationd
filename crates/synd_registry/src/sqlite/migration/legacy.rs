use rusqlite::Connection;
use sqlx::migrate::Migrator;

use super::{MigrationError, MigrationState};

static LEGACY_MIGRATIONS: Migrator = sqlx::migrate!("./db/legacy");

impl MigrationState {
    /// Only v0.4.0's five migrations and a single subscriber are supported.
    pub(super) fn detect_legacy(db: &Connection) -> Result<Self, MigrationError> {
        let mut statement =
            db.prepare("SELECT version, success, checksum FROM _sqlx_migrations ORDER BY version")?;
        let mut rows = statement.query([])?;
        for migration in LEGACY_MIGRATIONS.iter().take_while(|m| m.version <= 5) {
            let row = rows.next()?.ok_or(MigrationError::UnsupportedSqlx)?;
            if row.get::<_, i64>(0)? != migration.version
                || row.get::<_, i64>(1)? != 1
                || row.get::<_, Vec<u8>>(2)? != migration.checksum.as_ref()
            {
                return Err(MigrationError::UnsupportedSqlx);
            }
        }
        if rows.next()?.is_some() {
            return Err(MigrationError::UnsupportedSqlx);
        }

        // An empty timeline can outlive its subscriber's last subscription.
        let subscribers: i64 = db.query_row(
            "SELECT count(*) FROM (
                SELECT subscriber_id FROM timeline
                UNION SELECT subscriber_id FROM feed_subscription
                LIMIT 2
            )",
            [],
            |row| row.get(0),
        )?;
        if subscribers > 1 {
            return Err(MigrationError::MultipleSubscribers);
        }
        Ok(Self::V0_4_0)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rusqlite::Connection;
    use sqlx::{ConnectOptions as _, sqlite::SqliteConnectOptions};
    use tempfile::tempdir;

    use super::{LEGACY_MIGRATIONS, MigrationError, MigrationState};
    use crate::{RegistryDbError, sqlite::Db};

    async fn create_legacy_db(path: &Path) -> anyhow::Result<()> {
        let mut legacy = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .connect()
            .await?;
        LEGACY_MIGRATIONS.run_to(5, &mut legacy).await?;
        sqlx::Connection::close(legacy).await?;
        Ok(())
    }

    #[tokio::test]
    async fn rejects_changed_migration_history() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        create_legacy_db(&path).await?;
        let db = Connection::open(path)?;
        db.execute(
            "UPDATE _sqlx_migrations SET checksum = x'00' WHERE version = 5",
            [],
        )?;
        assert!(matches!(
            MigrationState::detect_legacy(&db),
            Err(MigrationError::UnsupportedSqlx)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn leaves_legacy_database_unchanged_until_import() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        create_legacy_db(&path).await?;
        let before = std::fs::read(&path)?;

        let Err(RegistryDbError::Permanent(err)) = Db::migrate_and_open(&path).await else {
            panic!("expected a legacy database to require import");
        };
        assert!(matches!(
            err.downcast_ref::<MigrationError>(),
            Some(MigrationError::ImportRequired)
        ));
        assert_eq!(std::fs::read(path)?, before);
        Ok(())
    }

    #[tokio::test]
    async fn checks_subscribers_across_timelines_and_subscriptions() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        create_legacy_db(&path).await?;
        let db = Connection::open(path)?;
        db.execute_batch(
            "INSERT INTO timeline (subscriber_id) VALUES ('a');
             INSERT INTO feed (pk, url) VALUES (1, 'https://example.org/');
             INSERT INTO feed_subscription (subscriber_id, feed_pk, crawl_policy_json, subscribed_at)
             VALUES ('a', 1, '{}', '2026-12-01T00:00:00Z');",
        )?;
        assert!(matches!(
            MigrationState::detect_legacy(&db)?,
            MigrationState::V0_4_0
        ));
        db.execute("UPDATE feed_subscription SET subscriber_id = 'b'", [])?;
        assert!(matches!(
            MigrationState::detect_legacy(&db),
            Err(MigrationError::MultipleSubscribers)
        ));
        Ok(())
    }
}
