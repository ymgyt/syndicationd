use std::path::Path;

use api::{dependency::Dependency, serve::ServeOptions, shutdown::Shutdown};
use registry::{FeedRegistry, FeedRegistryConfig, db::Db, journal::WorkerSet};

use crate::{Database, Result};

/// Prepared synd-api dependency graph for one database.
pub(crate) struct ApiService {
    dependency: Dependency,
    event_workers: WorkerSet,
}

impl ApiService {
    pub(crate) async fn from_database(
        database: &Database,
        serve_options: ServeOptions,
        shutdown: &Shutdown,
    ) -> Result<Self> {
        Self::from_database_path(database.sqlite_path(), serve_options, shutdown).await
    }

    pub(crate) async fn from_database_path(
        database_path: &Path,
        serve_options: ServeOptions,
        shutdown: &Shutdown,
    ) -> Result<Self> {
        let db = open_sqlite_registry_db(database_path).await?;
        let config = FeedRegistryConfig::default();
        let (registry, event_workers) =
            FeedRegistry::start(db, config, shutdown.cancellation_token());

        let dependency = Dependency::new(registry, serve_options);

        Ok(Self {
            dependency,
            event_workers,
        })
    }

    pub(crate) fn into_parts(self) -> (Dependency, WorkerSet) {
        (self.dependency, self.event_workers)
    }
}

/// Opens and migrates the SQLite registry database.
async fn open_sqlite_registry_db(path: &Path) -> Result<Db> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    Ok(Db::migrate_and_open(path).await?)
}
