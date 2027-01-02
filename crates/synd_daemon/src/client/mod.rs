//! Connect to a daemon and manage its lifecycle.

mod acquisition;
mod launch;
mod status;

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use bon::bon;
#[cfg(unix)]
use rustix::process::Signal;
use tokio::time::sleep;

use crate::{
    Error, Result, RuntimeDatabase, SessionConfig, SessionRequirements,
    connection::RuntimeEndpointConnector,
    placement::{PlacementRoot, PlacementSpec},
};
#[cfg(unix)]
use crate::{
    claim::{
        DaemonClaim, DaemonClaimLockAcquirer, SignalTarget, remove_stale_claim,
        wait_until_claim_released,
    },
    connection::RuntimeEndpointConnectionStatus,
    startup::{StartupLock, StartupLockAcquirer, StartupLockAcquisition},
};

use acquisition::Acquisition;

pub use crate::session::Session;
pub use launch::{Executable, LaunchConfig, LaunchInfo, LaunchLog};
pub use status::{PlacementSummary, ShutdownResult, State, Status};

const SHUTDOWN_WAIT_INTERVAL: Duration = Duration::from_millis(50);

/// Controls the daemon for one database, even before it starts.
#[derive(Debug, Clone)]
pub struct Client {
    placement: PlacementSpec,
    api: ApiClientConfig,
    session: SessionConfig,
    launch: LaunchConfig,
    requirements: SessionRequirements,
}

#[bon]
impl Client {
    /// Resolves the daemon paths without starting the daemon.
    #[builder]
    pub fn new(
        database: &RuntimeDatabase,
        #[builder(into)] runtime_root: PathBuf,
        launch: LaunchConfig,
        #[builder(default)] api: ApiClientConfig,
        #[builder(default)] session: SessionConfig,
        #[builder(default)] requirements: SessionRequirements,
    ) -> Result<Self> {
        let placement = PlacementRoot::from(runtime_root).resolve(database)?;
        Ok(Self {
            placement,
            api,
            session,
            launch,
            requirements,
        })
    }

    pub(crate) fn placement(&self) -> &PlacementSpec {
        &self.placement
    }

    #[cfg(unix)]
    fn api_client(&self) -> Result<client::Client> {
        Ok(client::Client::new_unix(
            self.placement.endpoint().path(),
            client::ClientOptions::new(self.api.request_timeout(), self.api.user_agent()),
        )?)
    }

    #[cfg(not(unix))]
    fn api_client(&self) -> Result<client::Client> {
        Err(Error::UnsupportedTransport {
            context: "daemon API transport",
        })
    }

    /// Opens a session, starting or replacing the daemon if needed.
    pub async fn acquire_session(&self) -> Result<Session> {
        Acquisition::new(self).acquire().await
    }

    pub fn placement_summary(&self) -> PlacementSummary {
        PlacementSummary::from_placement(&self.placement)
    }

    /// Reports daemon status without starting it.
    pub async fn inspect(&self) -> Result<Status> {
        let state = self.probe_state().await?;
        let summary = self.placement_summary();
        if state == State::NotRunning {
            return Ok(Status::new(state, summary));
        }

        match self.api_client()?.daemon_status().await {
            Ok(status) => Ok(Status::running(summary, status.sessions().clone())),
            Err(error) if daemon_status_endpoint_missing(&error) => Ok(Status::new(state, summary)),
            Err(error) => Err(error.into()),
        }
    }

    /// Requests shutdown and waits for the endpoint to stop accepting connections.
    pub async fn shutdown(&self) -> Result<ShutdownResult> {
        if self.probe_state().await? == State::Running {
            self.api_client()?.shutdown_daemon().await?;
            self.wait_for_shutdown().await?;
        }

        Ok(ShutdownResult::new(Status::new(
            State::NotRunning,
            self.placement_summary(),
        )))
    }

    async fn probe_state(&self) -> Result<State> {
        let endpoint = self.placement.endpoint();
        let connection = RuntimeEndpointConnector::new(endpoint).try_connect().await;
        State::from_connection(connection, endpoint.path())
    }

    async fn wait_for_shutdown(&self) -> Result<()> {
        let deadline = Instant::now() + self.session.acquire_timeout();
        while self.probe_state().await? == State::Running {
            let now = Instant::now();
            if now >= deadline {
                return Err(Error::EndpointStopTimeout {
                    endpoint: self.placement.endpoint().path().to_path_buf(),
                });
            }
            sleep(SHUTDOWN_WAIT_INTERVAL.min(deadline - now)).await;
        }
        Ok(())
    }

    /// Stops the daemon by signal after verifying the process owns this instance.
    pub async fn force_shutdown(&self) -> Result<ShutdownResult> {
        #[cfg(unix)]
        {
            return self.force_shutdown_unix().await;
        }

        #[cfg(not(unix))]
        {
            Err(Error::UnsupportedTransport {
                context: "daemon control transport",
            })
        }
    }

    #[cfg(unix)]
    async fn force_shutdown_unix(&self) -> Result<ShutdownResult> {
        let placement = self.placement().clone();
        let summary = PlacementSummary::from_placement(&placement);
        let _startup_lock = acquire_startup_lock(&placement)?;

        let Some(claim) = DaemonClaim::read(placement.daemon_claim_path())? else {
            return self.shutdown_without_claim(placement, summary).await;
        };

        let claim_lock = DaemonClaimLockAcquirer::new(placement.daemon_claim_lock_path());
        if !claim_lock.is_held()? {
            return self
                .shutdown_with_stale_claim(placement, summary, "daemon claim lock is not held")
                .await;
        }

        let target = SignalTarget::validate(&placement, &claim)?;
        if !target.send(Signal::TERM)? {
            remove_stale_claim(placement.daemon_claim_path())?;
            return Ok(ShutdownResult::new(Status::new(State::NotRunning, summary)));
        }

        let timeout = self.session.acquire_timeout();
        if !wait_until_claim_released(placement.daemon_claim_lock_path(), timeout).await? {
            let target = SignalTarget::validate(&placement, &claim)?;
            let _ = target.send(Signal::KILL)?;
            if !wait_until_claim_released(placement.daemon_claim_lock_path(), timeout).await? {
                return Err(Error::ForceShutdownTimeout { pid: claim.pid() });
            }
        }

        remove_stale_claim(placement.daemon_claim_path())?;

        Ok(ShutdownResult::new(Status::new(State::NotRunning, summary)))
    }

    #[cfg(unix)]
    async fn shutdown_without_claim(
        &self,
        placement: PlacementSpec,
        summary: PlacementSummary,
    ) -> Result<ShutdownResult> {
        match RuntimeEndpointConnector::new(placement.endpoint())
            .try_connect()
            .await
        {
            RuntimeEndpointConnectionStatus::Missing | RuntimeEndpointConnectionStatus::Stale => {
                Ok(ShutdownResult::new(Status::new(State::NotRunning, summary)))
            }
            RuntimeEndpointConnectionStatus::Connected
            | RuntimeEndpointConnectionStatus::Unavailable => Err(Error::ForceShutdownRefused {
                reason: format!(
                    "daemon claim is missing at {}; cannot prove endpoint owner",
                    placement.daemon_claim_path().path().display()
                ),
            }),
            #[cfg(not(unix))]
            RuntimeEndpointConnectionStatus::UnsupportedTransport => {
                Err(Error::UnsupportedTransport {
                    context: "daemon control transport",
                })
            }
        }
    }

    #[cfg(unix)]
    async fn shutdown_with_stale_claim(
        &self,
        placement: PlacementSpec,
        summary: PlacementSummary,
        reason: &'static str,
    ) -> Result<ShutdownResult> {
        match RuntimeEndpointConnector::new(placement.endpoint())
            .try_connect()
            .await
        {
            RuntimeEndpointConnectionStatus::Missing | RuntimeEndpointConnectionStatus::Stale => {
                remove_stale_claim(placement.daemon_claim_path())?;
                Ok(ShutdownResult::new(Status::new(State::NotRunning, summary)))
            }
            RuntimeEndpointConnectionStatus::Connected
            | RuntimeEndpointConnectionStatus::Unavailable => Err(Error::ForceShutdownRefused {
                reason: format!(
                    "{reason}; refusing to use stale daemon claim while endpoint {} is not stopped",
                    placement.endpoint().path().display()
                ),
            }),
            #[cfg(not(unix))]
            RuntimeEndpointConnectionStatus::UnsupportedTransport => {
                Err(Error::UnsupportedTransport {
                    context: "daemon control transport",
                })
            }
        }
    }
}

fn daemon_status_endpoint_missing(error: &client::SyndApiError) -> bool {
    matches!(
        error,
        client::SyndApiError::HttpStatus {
            status,
            url: Some(url),
        } if status.as_u16() == 404 && url.path() == protocol::daemon::STATUS_PATH
    )
}

#[cfg(unix)]
fn acquire_startup_lock(placement: &PlacementSpec) -> Result<StartupLock> {
    match StartupLockAcquirer::new(placement.startup_lock_path()).try_acquire()? {
        StartupLockAcquisition::Acquired(lock) => Ok(lock),
        StartupLockAcquisition::AlreadyHeld => Err(Error::ForceShutdownRefused {
            reason: format!(
                "startup lock is already held at {}",
                placement.startup_lock_path().path().display()
            ),
        }),
        #[cfg(not(unix))]
        StartupLockAcquisition::UnsupportedTransport => Err(Error::UnsupportedTransport {
            context: "daemon startup lock",
        }),
    }
}

/// Configuration for `synd_api` client
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiClientConfig {
    request_timeout: Duration,
    user_agent: String,
}

impl ApiClientConfig {
    pub fn new(request_timeout: Duration, user_agent: impl Into<String>) -> Self {
        Self {
            request_timeout,
            user_agent: user_agent.into(),
        }
    }

    pub fn request_timeout(&self) -> Duration {
        self.request_timeout
    }

    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }
}

impl Default for ApiClientConfig {
    fn default() -> Self {
        Self::new(
            Duration::from_secs(30),
            concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION")),
        )
    }
}
