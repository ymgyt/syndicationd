use std::{path::PathBuf, process::ExitStatus};

use protocol::CapabilitySet;

use thiserror::Error;

use crate::LaunchInfo;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    RegistryDb(#[from] registry::RegistryDbError),

    #[error(transparent)]
    Api(Box<client::SyndApiError>),

    #[error(transparent)]
    ServerApi(Box<api::Error>),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error("{context} endpoint unavailable: {}", endpoint.display())]
    EndpointUnavailable {
        context: &'static str,
        endpoint: PathBuf,
    },

    #[error("{context} transport unsupported")]
    UnsupportedTransport { context: &'static str },

    #[error(
        "daemon at {} is missing required session capabilities: {missing_capabilities}",
        endpoint.display()
    )]
    MissingSessionCapabilities {
        endpoint: PathBuf,
        missing_capabilities: CapabilitySet,
    },

    #[error("refusing to remove non-socket daemon endpoint {}", path.display())]
    NonSocketEndpoint { path: PathBuf },

    #[error(
        "daemon exited before endpoint became ready: {status}; daemon log: {}",
        launch.log().display()
    )]
    DaemonExitedBeforeReady {
        status: ExitStatus,
        launch: LaunchInfo,
    },

    #[error(
        "timed out waiting for launched daemon endpoint {} to become ready; daemon log: {}",
        endpoint.display(),
        launch.log().display()
    )]
    DaemonEndpointReadyTimeout {
        endpoint: PathBuf,
        launch: LaunchInfo,
    },

    #[error("timed out waiting for daemon endpoint {} to become ready", endpoint.display())]
    EndpointReadyTimeout { endpoint: PathBuf },

    #[error("timed out waiting for daemon at {} to stop", endpoint.display())]
    EndpointStopTimeout { endpoint: PathBuf },

    #[error("automatic daemon startup requires a configured executable")]
    DaemonExecutableRequired,

    #[error("daemon startup already in progress at {}", path.display())]
    StartupInProgress { path: PathBuf },

    #[error("another daemon already serves {}; use its --runtime-root or stop it first", database.display())]
    DatabaseAlreadyServed { database: PathBuf },

    #[error("daemon claim lock is already held at {}", path.display())]
    DaemonClaimLockAlreadyHeld { path: PathBuf },

    #[error("daemon is incompatible at {}; {suggestion}", endpoint.display())]
    IncompatibleDaemon {
        endpoint: PathBuf,
        suggestion: String,
    },

    #[error("failed to stop incompatible daemon at {}; {suggestion}", endpoint.display())]
    IncompatibleDaemonShutdown {
        endpoint: PathBuf,
        suggestion: String,
        #[source]
        source: Box<client::SyndApiError>,
    },

    #[error("timed out stopping incompatible daemon at {}; {suggestion}", endpoint.display())]
    IncompatibleDaemonStopTimeout {
        endpoint: PathBuf,
        suggestion: String,
    },
}

impl Error {
    /// Retry only if no session could have been registered.
    pub(crate) fn can_retry_session_open(&self) -> bool {
        let Self::Api(error) = self else { return false };
        match error.as_ref() {
            client::SyndApiError::SendRequest(source) => source.is_connect(),
            client::SyndApiError::OpenSession(_) => {
                error.retryability() == client::Retryability::Retryable
            }
            _ => false,
        }
    }

    pub(crate) fn is_daemon_unreachable(&self) -> bool {
        match self {
            Self::EndpointUnavailable { .. } => true,
            Self::Api(error) => match error.as_ref() {
                // No response headers arrived, including reset and early EOF.
                client::SyndApiError::SendRequest(_) => true,
                client::SyndApiError::DecodeResponse(source) => source.is_timeout(),
                _ => false,
            },
            _ => false,
        }
    }
}

impl From<client::SyndApiError> for Error {
    fn from(source: client::SyndApiError) -> Self {
        Self::Api(Box::new(source))
    }
}

impl From<api::Error> for Error {
    fn from(source: api::Error) -> Self {
        Self::ServerApi(Box::new(source))
    }
}
