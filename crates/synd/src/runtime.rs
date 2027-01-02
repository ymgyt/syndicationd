use std::time::Duration;

use anyhow::Context as _;
use client::Client;
use daemon::{Database, Session, ShutdownResult, Status, server};
use tracing::warn;

use crate::config::ConfigResolver;

const SESSION_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) struct FeedRuntime {
    daemon: daemon::Client,
}

impl FeedRuntime {
    pub(crate) fn new(config: &ConfigResolver) -> anyhow::Result<Self> {
        let server = server::Config::builder()
            .database(Database::sqlite(config.sqlite_db()))
            .runtime_root(config.daemon_runtime_root())
            .log_file(config.log_file())
            .lease_duration(config.daemon_session_lease_duration())
            .idle_shutdown_grace(config.daemon_session_idle_shutdown_grace())
            .build();
        let daemon = daemon::Client::builder()
            .server(server)
            .request_timeout(config.api_timeout())
            .acquire_timeout(SESSION_ACQUIRE_TIMEOUT)
            .build()
            .context("Failed to resolve runtime placement")?;

        Ok(Self { daemon })
    }

    pub(crate) async fn acquire_session(&self) -> anyhow::Result<Session> {
        self.daemon
            .acquire_session()
            .await
            .context("Failed to acquire runtime session")
    }

    /// Keeps the daemon session open for a CLI request and closes it even if the request fails.
    pub(crate) async fn with_session<T, E>(
        &self,
        request: impl AsyncFnOnce(&Client) -> Result<T, E>,
    ) -> anyhow::Result<T>
    where
        E: Into<anyhow::Error>,
    {
        let session = self.acquire_session().await?;
        let result = request(session.client()).await;
        if let Err(err) = session.close().await {
            warn!("Failed to close runtime session: {err}");
        }
        result.map_err(Into::into)
    }

    pub(crate) fn into_daemon_client(self) -> daemon::Client {
        self.daemon
    }

    pub(crate) async fn inspect_daemon(&self) -> anyhow::Result<Status> {
        self.daemon
            .inspect()
            .await
            .context("Failed to inspect daemon")
    }

    pub(crate) async fn shutdown_daemon(&self, force: bool) -> anyhow::Result<ShutdownResult> {
        let result = if force {
            self.daemon.force_shutdown().await
        } else {
            self.daemon.shutdown().await
        };

        result.context("Failed to shutdown daemon")
    }
}
