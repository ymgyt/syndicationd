#![allow(clippy::needless_raw_string_hashes)]

use sqlx::{Sqlite, SqlitePool, Transaction};

use self::error::{IntoDbResult, SqliteResult};
use crate::{
    RegistryDbError, RegistryDbResult,
    db::{CommitTx, FeedRegistryDb},
};

mod blob;
mod codec;
mod compression;
mod connection;
mod crawl;
pub(crate) mod db2;
mod entry;
mod error;
mod feed;
mod journal;
mod pagination;
mod subscription;
mod timeline;

pub use connection::MigrationError;

/// SQLite-backed registry database handle.
#[derive(Clone)]
pub struct SqliteFeedRegistryDb {
    pool: SqlitePool,
    pub(crate) db2: db2::Db,
}

/// `SQLite` transaction used to atomically update registry state and event progress.
pub struct SqliteRegistryTx<'a> {
    tx: Transaction<'a, Sqlite>,
}

impl FeedRegistryDb for SqliteFeedRegistryDb {
    type Tx<'a> = SqliteRegistryTx<'a>;

    async fn begin(&self) -> Result<Self::Tx<'_>, RegistryDbError> {
        // Projectors read the journal before writing. Reserve the writer before
        // a Toasty transaction can commit and invalidate their WAL snapshot.
        let tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(RegistryDbError::retryable)?;
        Ok(SqliteRegistryTx { tx })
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
