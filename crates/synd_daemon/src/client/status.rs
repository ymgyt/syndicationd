use std::path::{Path, PathBuf};

use protocol::daemon::DaemonSessionStatus;

use crate::{Error, Result, connection::RuntimeEndpointConnectionStatus, placement::PlacementSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Running,
    NotRunning,
}

impl State {
    pub(super) fn from_connection(
        connection: RuntimeEndpointConnectionStatus,
        endpoint: &Path,
    ) -> Result<Self> {
        match connection {
            RuntimeEndpointConnectionStatus::Connected => Ok(Self::Running),
            RuntimeEndpointConnectionStatus::Missing | RuntimeEndpointConnectionStatus::Stale => {
                Ok(Self::NotRunning)
            }
            RuntimeEndpointConnectionStatus::Unavailable => Err(Error::EndpointUnavailable {
                context: "daemon endpoint",
                endpoint: endpoint.to_path_buf(),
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    state: State,
    placement: PlacementSummary,
    sessions: Option<DaemonSessionStatus>,
}

impl Status {
    pub(crate) fn new(state: State, placement: PlacementSummary) -> Self {
        Self {
            state,
            placement,
            sessions: None,
        }
    }

    pub(crate) fn running(placement: PlacementSummary, sessions: DaemonSessionStatus) -> Self {
        Self {
            state: State::Running,
            placement,
            sessions: Some(sessions),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn placement(&self) -> &PlacementSummary {
        &self.placement
    }

    pub fn sessions(&self) -> Option<&DaemonSessionStatus> {
        self.sessions.as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementSummary {
    runtime_root: PathBuf,
    runtime_instance_id: String,
    database: PathBuf,
    endpoint: PathBuf,
    startup_lock: PathBuf,
    daemon_claim: PathBuf,
    daemon_claim_lock: PathBuf,
}

impl PlacementSummary {
    pub(crate) fn from_placement(placement: &PlacementSpec) -> Self {
        Self {
            runtime_root: placement.root().path().to_path_buf(),
            runtime_instance_id: placement.instance().id().to_string(),
            database: placement.instance().canonical_database_path().to_path_buf(),
            endpoint: placement.endpoint().path().to_path_buf(),
            startup_lock: placement.startup_lock_path().path().to_path_buf(),
            daemon_claim: placement.daemon_claim_path().path().to_path_buf(),
            daemon_claim_lock: placement.daemon_claim_lock_path().path().to_path_buf(),
        }
    }

    pub fn runtime_root(&self) -> &Path {
        &self.runtime_root
    }

    pub fn runtime_instance_id(&self) -> &str {
        &self.runtime_instance_id
    }

    pub fn database(&self) -> &Path {
        &self.database
    }

    pub fn endpoint(&self) -> &Path {
        &self.endpoint
    }

    pub fn startup_lock(&self) -> &Path {
        &self.startup_lock
    }

    pub fn daemon_claim(&self) -> &Path {
        &self.daemon_claim
    }

    pub fn daemon_claim_lock(&self) -> &Path {
        &self.daemon_claim_lock
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShutdownResult {
    status: Status,
}

impl ShutdownResult {
    pub fn new(status: Status) -> Self {
        Self { status }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }
}

#[cfg(test)]
mod tests {
    use super::State;
    use crate::{Error, connection::RuntimeEndpointConnectionStatus};
    use core::assert_matches;
    use std::path::Path;

    #[test]
    fn state_from_endpoint_connection() {
        let endpoint = Path::new("daemon.sock");
        for (connection, expected) in [
            (RuntimeEndpointConnectionStatus::Connected, State::Running),
            (RuntimeEndpointConnectionStatus::Missing, State::NotRunning),
            (RuntimeEndpointConnectionStatus::Stale, State::NotRunning),
        ] {
            assert_eq!(
                State::from_connection(connection, endpoint).unwrap(),
                expected
            );
        }
        assert_matches!(
            State::from_connection(RuntimeEndpointConnectionStatus::Unavailable, endpoint),
            Err(Error::EndpointUnavailable { .. })
        );
        #[cfg(not(unix))]
        assert_matches!(
            State::from_connection(
                RuntimeEndpointConnectionStatus::UnsupportedTransport,
                endpoint
            ),
            Err(Error::UnsupportedTransport { .. })
        );
    }
}
