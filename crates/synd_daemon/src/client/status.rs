use std::path::Path;

use protocol::daemon::DaemonSessionStatus;

use crate::{Error, Instance, Result, connection::EndpointConnectionStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Running,
    NotRunning,
    /// The daemon owns a PID record but its API is unavailable.
    Unresponsive,
}

impl State {
    pub(super) fn from_connection(
        connection: EndpointConnectionStatus,
        endpoint: &Path,
    ) -> Result<Self> {
        match connection {
            EndpointConnectionStatus::Connected => Ok(Self::Running),
            EndpointConnectionStatus::Missing | EndpointConnectionStatus::Stale => {
                Ok(Self::NotRunning)
            }
            EndpointConnectionStatus::Unavailable => Err(Error::EndpointUnavailable {
                context: "daemon endpoint",
                endpoint: endpoint.to_path_buf(),
            }),
            #[cfg(not(unix))]
            EndpointConnectionStatus::UnsupportedTransport => Err(Error::UnsupportedTransport {
                context: "daemon control transport",
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    state: State,
    pid: Option<u32>,
    instance: Instance,
    sessions: Option<DaemonSessionStatus>,
}

impl Status {
    pub(crate) fn new(state: State, instance: Instance) -> Self {
        Self {
            state,
            instance,
            pid: None,
            sessions: None,
        }
    }

    pub(crate) fn running(instance: Instance, sessions: DaemonSessionStatus) -> Self {
        Self {
            state: State::Running,
            instance,
            pid: None,
            sessions: Some(sessions),
        }
    }

    pub(super) fn with_pid(mut self, pid: Option<u32>) -> Self {
        self.pid = pid;
        if pid.is_some() && self.state == State::NotRunning {
            self.state = State::Unresponsive;
        }
        self
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// PID reported by the local server, if it still holds its process record.
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn instance(&self) -> &Instance {
        &self.instance
    }

    pub fn sessions(&self) -> Option<&DaemonSessionStatus> {
        self.sessions.as_ref()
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
    use crate::{Error, connection::EndpointConnectionStatus};
    use core::assert_matches;
    use std::path::Path;

    #[test]
    fn state_from_endpoint_connection() {
        let endpoint = Path::new("daemon.sock");
        for (connection, expected) in [
            (EndpointConnectionStatus::Connected, State::Running),
            (EndpointConnectionStatus::Missing, State::NotRunning),
            (EndpointConnectionStatus::Stale, State::NotRunning),
        ] {
            assert_eq!(
                State::from_connection(connection, endpoint).unwrap(),
                expected
            );
        }
        assert_matches!(
            State::from_connection(EndpointConnectionStatus::Unavailable, endpoint),
            Err(Error::EndpointUnavailable { .. })
        );
        #[cfg(not(unix))]
        assert_matches!(
            State::from_connection(EndpointConnectionStatus::UnsupportedTransport, endpoint),
            Err(Error::UnsupportedTransport { .. })
        );
    }
}
