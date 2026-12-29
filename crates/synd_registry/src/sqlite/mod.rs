use toasty_core::driver::operation::TransactionMode;

use crate::RegistryDbError;

mod blob;
mod codec;
mod compression;
mod connection;
mod crawl_request;
mod crawl_result;
mod crawl_state;
mod crawl_target;
mod document;
mod error;
mod feed;
mod journal;
mod migration;
mod model;
mod pagination;
mod query;
mod subscription;
mod timeline;

// Bound the number of SQLite bind parameters per statement.
const CHUNK_SIZE: usize = 500;

/// Registry operations backed by the shared Toasty connection pool.
#[derive(Clone)]
pub struct Db {
    inner: toasty::Db,
}

impl Db {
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
}
