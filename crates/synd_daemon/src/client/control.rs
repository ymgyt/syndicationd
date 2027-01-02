use std::time::{Duration, Instant};

use tokio::time::sleep;

use crate::{
    Error, Result,
    connection::{RuntimeEndpointConnectionStatus, RuntimeEndpointConnector},
    placement::PlacementSpec,
};

const SHUTDOWN_WAIT_INTERVAL: Duration = Duration::from_millis(50);

/// Facts collected before selecting a daemon control action.
#[derive(Debug, Clone)]
pub(super) struct DaemonControlContext {
    pub(super) placement: PlacementSpec,
    pub(super) endpoint_connection: RuntimeEndpointConnectionStatus,
}

/// Branch selected for daemon status inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DaemonStatusDecision {
    RequestStatus {
        placement: PlacementSpec,
    },
    AlreadyStopped {
        placement: PlacementSpec,
    },
    FailUnavailableEndpoint {
        placement: PlacementSpec,
    },
    #[cfg(not(unix))]
    FailUnsupportedTransport {
        placement: PlacementSpec,
    },
}

impl From<DaemonControlContext> for DaemonStatusDecision {
    fn from(context: DaemonControlContext) -> Self {
        match context.endpoint_connection {
            RuntimeEndpointConnectionStatus::Connected => Self::RequestStatus {
                placement: context.placement,
            },
            RuntimeEndpointConnectionStatus::Missing | RuntimeEndpointConnectionStatus::Stale => {
                Self::AlreadyStopped {
                    placement: context.placement,
                }
            }
            RuntimeEndpointConnectionStatus::Unavailable => Self::FailUnavailableEndpoint {
                placement: context.placement,
            },
            #[cfg(not(unix))]
            RuntimeEndpointConnectionStatus::UnsupportedTransport => {
                Self::FailUnsupportedTransport {
                    placement: context.placement,
                }
            }
        }
    }
}

/// Branch selected for daemon shutdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DaemonShutdownDecision {
    RequestShutdown {
        placement: PlacementSpec,
    },
    AlreadyStopped {
        placement: PlacementSpec,
    },
    FailUnavailableEndpoint {
        placement: PlacementSpec,
    },
    #[cfg(not(unix))]
    FailUnsupportedTransport {
        placement: PlacementSpec,
    },
}

impl From<DaemonControlContext> for DaemonShutdownDecision {
    fn from(context: DaemonControlContext) -> Self {
        match context.endpoint_connection {
            RuntimeEndpointConnectionStatus::Connected => Self::RequestShutdown {
                placement: context.placement,
            },
            RuntimeEndpointConnectionStatus::Missing | RuntimeEndpointConnectionStatus::Stale => {
                Self::AlreadyStopped {
                    placement: context.placement,
                }
            }
            RuntimeEndpointConnectionStatus::Unavailable => Self::FailUnavailableEndpoint {
                placement: context.placement,
            },
            #[cfg(not(unix))]
            RuntimeEndpointConnectionStatus::UnsupportedTransport => {
                Self::FailUnsupportedTransport {
                    placement: context.placement,
                }
            }
        }
    }
}

pub(super) fn daemon_status_endpoint_missing(error: &client::SyndApiError) -> bool {
    matches!(
        error,
        client::SyndApiError::HttpStatus {
            status,
            url: Some(url),
        } if status.as_u16() == 404 && url.path() == protocol::daemon::STATUS_PATH
    )
}

/// Waits until the daemon endpoint stops accepting connections.
pub(super) struct DaemonShutdownWaiter {
    placement: PlacementSpec,
    timeout: Duration,
}

impl DaemonShutdownWaiter {
    pub(super) fn new(placement: PlacementSpec, timeout: Duration) -> Self {
        Self { placement, timeout }
    }

    pub(super) async fn wait(&self) -> Result<()> {
        let deadline = Instant::now() + self.timeout;

        loop {
            let endpoint_connection = RuntimeEndpointConnector::new(self.placement.endpoint())
                .try_connect()
                .await;
            match endpoint_connection {
                RuntimeEndpointConnectionStatus::Missing
                | RuntimeEndpointConnectionStatus::Stale => {
                    return Ok(());
                }
                RuntimeEndpointConnectionStatus::Connected => {}
                RuntimeEndpointConnectionStatus::Unavailable => {
                    return Err(Error::EndpointUnavailable {
                        context: "daemon endpoint",
                        endpoint: self.placement.endpoint().path().to_path_buf(),
                    });
                }
                #[cfg(not(unix))]
                RuntimeEndpointConnectionStatus::UnsupportedTransport => {
                    return Err(Error::UnsupportedTransport {
                        context: "daemon control transport",
                    });
                }
            }

            let now = Instant::now();
            if now >= deadline {
                return Err(Error::EndpointStopTimeout {
                    endpoint: self.placement.endpoint().path().to_path_buf(),
                });
            }

            sleep(SHUTDOWN_WAIT_INTERVAL.min(deadline - now)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        RuntimeDatabase,
        connection::RuntimeEndpointConnectionStatus,
        instance::RuntimeInstance,
        placement::{PlacementRoot, PlacementSpec},
    };

    use super::{DaemonControlContext, DaemonShutdownDecision, DaemonStatusDecision};

    mod status {
        use super::*;

        #[test]
        fn from_endpoint_connection() {
            let cases = [
                (RuntimeEndpointConnectionStatus::Connected, "request_status"),
                (RuntimeEndpointConnectionStatus::Missing, "already_stopped"),
                (RuntimeEndpointConnectionStatus::Stale, "already_stopped"),
                (
                    RuntimeEndpointConnectionStatus::Unavailable,
                    "fail_unavailable_endpoint",
                ),
            ];

            for (endpoint_connection, expected_path) in cases {
                let decision = DaemonStatusDecision::from(context_with(endpoint_connection));

                assert_eq!(status_decision_path(&decision), expected_path);
            }

            #[cfg(not(unix))]
            {
                let decision = DaemonStatusDecision::from(context_with(
                    RuntimeEndpointConnectionStatus::UnsupportedTransport,
                ));

                assert_eq!(
                    status_decision_path(&decision),
                    "fail_unsupported_transport"
                );
            }
        }
    }

    mod shutdown_decision {
        use super::*;

        #[test]
        fn from_endpoint_connection() {
            let cases = [
                (
                    RuntimeEndpointConnectionStatus::Connected,
                    "request_shutdown",
                ),
                (RuntimeEndpointConnectionStatus::Missing, "already_stopped"),
                (RuntimeEndpointConnectionStatus::Stale, "already_stopped"),
                (
                    RuntimeEndpointConnectionStatus::Unavailable,
                    "fail_unavailable_endpoint",
                ),
            ];

            for (endpoint_connection, expected_path) in cases {
                let decision = DaemonShutdownDecision::from(context_with(endpoint_connection));

                assert_eq!(shutdown_decision_path(&decision), expected_path);
            }

            #[cfg(not(unix))]
            {
                let decision = DaemonShutdownDecision::from(context_with(
                    RuntimeEndpointConnectionStatus::UnsupportedTransport,
                ));

                assert_eq!(
                    shutdown_decision_path(&decision),
                    "fail_unsupported_transport"
                );
            }
        }
    }

    fn context_with(endpoint_connection: RuntimeEndpointConnectionStatus) -> DaemonControlContext {
        DaemonControlContext {
            placement: placement(),
            endpoint_connection,
        }
    }

    fn placement() -> PlacementSpec {
        let tmp = tempfile::tempdir().unwrap();
        let instance =
            RuntimeInstance::from_database(&RuntimeDatabase::sqlite(tmp.path().join("synd.db")))
                .unwrap();

        PlacementSpec::from_instance(PlacementRoot::from(tmp.path().join("runtime")), instance)
    }

    fn shutdown_decision_path(decision: &DaemonShutdownDecision) -> &'static str {
        match decision {
            DaemonShutdownDecision::RequestShutdown { .. } => "request_shutdown",
            DaemonShutdownDecision::AlreadyStopped { .. } => "already_stopped",
            DaemonShutdownDecision::FailUnavailableEndpoint { .. } => "fail_unavailable_endpoint",
            #[cfg(not(unix))]
            DaemonShutdownDecision::FailUnsupportedTransport { .. } => "fail_unsupported_transport",
        }
    }

    fn status_decision_path(decision: &DaemonStatusDecision) -> &'static str {
        match decision {
            DaemonStatusDecision::RequestStatus { .. } => "request_status",
            DaemonStatusDecision::AlreadyStopped { .. } => "already_stopped",
            DaemonStatusDecision::FailUnavailableEndpoint { .. } => "fail_unavailable_endpoint",
            #[cfg(not(unix))]
            DaemonStatusDecision::FailUnsupportedTransport { .. } => "fail_unsupported_transport",
        }
    }
}
