//! Connect to a daemon and manage its lifecycle.

mod acquisition;
mod control;
mod launch;
mod status;

pub use crate::session::Session;
use acquisition::SessionAcquisition;
pub use launch::{Executable, LaunchConfig, LaunchInfo, LaunchLog};
pub use status::{PlacementSummary, ShutdownResult, State, Status};
use std::{path::PathBuf, time::Duration};

use crate::{
    Result, RuntimeDatabase, SessionConfig, SessionRequirements,
    placement::{PlacementRoot, PlacementSpec},
};

/// Controls the daemon for one database, even before it starts.
#[derive(Debug, Clone)]
pub struct Client {
    config: Config,
    placement: PlacementSpec,
}

impl Client {
    pub fn try_new(config: Config) -> Result<Self> {
        let placement = config.root.resolve(config.database())?;

        Ok(Self { config, placement })
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub(crate) fn placement(&self) -> &PlacementSpec {
        &self.placement
    }

    pub fn placement_summary(&self) -> PlacementSummary {
        PlacementSummary::from_placement(&self.placement)
    }

    /// Opens a session, starting or replacing the daemon if needed.
    pub async fn acquire_session(&self) -> Result<Session> {
        SessionAcquisition::new(self).acquire().await
    }
}

/// Connection, session and launch settings for a daemon client.
#[derive(Debug, Clone)]
pub struct Config {
    database: RuntimeDatabase,
    client: ApiClientConfig,
    session: SessionConfig,
    launch: LaunchConfig,
    requirements: SessionRequirements,
    root: PlacementRoot,
}

impl Config {
    pub fn new(
        database: RuntimeDatabase,
        runtime_root: impl Into<PathBuf>,
        launch: LaunchConfig,
    ) -> Self {
        Self {
            database,
            client: ApiClientConfig::default(),
            session: SessionConfig::default(),
            launch,
            requirements: SessionRequirements::default(),
            root: PlacementRoot::from(runtime_root.into()),
        }
    }

    #[must_use]
    pub fn with_api_client(mut self, client: ApiClientConfig) -> Self {
        self.client = client;
        self
    }

    #[must_use]
    pub fn with_api_timeout(
        self,
        request_timeout: Duration,
        user_agent: impl Into<String>,
    ) -> Self {
        self.with_api_client(ApiClientConfig::new(request_timeout, user_agent))
    }

    #[must_use]
    pub fn with_session(mut self, session: SessionConfig) -> Self {
        self.session = session;
        self
    }

    #[must_use]
    pub fn with_session_timeout(self, acquire_timeout: Duration) -> Self {
        self.with_session(SessionConfig::new(acquire_timeout))
    }

    #[must_use]
    pub fn with_daemon_session_lease_duration(mut self, lease_duration: Duration) -> Self {
        self.launch = self.launch.with_session_lease_duration(lease_duration);
        self
    }

    #[must_use]
    pub fn with_daemon_session_idle_shutdown_grace(
        mut self,
        idle_shutdown_grace: Duration,
    ) -> Self {
        self.launch = self
            .launch
            .with_session_idle_shutdown_grace(idle_shutdown_grace);
        self
    }

    #[must_use]
    pub fn with_requirements(mut self, requirements: SessionRequirements) -> Self {
        self.requirements = requirements;
        self
    }

    pub fn database(&self) -> &RuntimeDatabase {
        &self.database
    }

    pub fn client(&self) -> &ApiClientConfig {
        &self.client
    }

    pub fn session(&self) -> &SessionConfig {
        &self.session
    }

    pub fn launch(&self) -> &LaunchConfig {
        &self.launch
    }

    pub fn requirements(&self) -> &SessionRequirements {
        &self.requirements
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
