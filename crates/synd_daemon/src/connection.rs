#[cfg(unix)]
use std::{io::ErrorKind, path::Path};
#[cfg(unix)]
use tokio::net::UnixStream;

use crate::uds::UdsEndpoint;

/// Transport-level connection check for a daemon endpoint.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EndpointConnector<'a> {
    endpoint: &'a UdsEndpoint,
}

impl<'a> EndpointConnector<'a> {
    pub(crate) fn new(endpoint: &'a UdsEndpoint) -> Self {
        Self { endpoint }
    }

    #[cfg(unix)]
    pub(crate) async fn try_connect(&self) -> EndpointConnectionStatus {
        match EndpointPathState::inspect(self.endpoint.path()) {
            EndpointPathState::Missing => return EndpointConnectionStatus::Missing,
            EndpointPathState::Present => {}
            EndpointPathState::Unavailable => {
                return EndpointConnectionStatus::Unavailable;
            }
        }

        match UnixStream::connect(self.endpoint.path()).await {
            Ok(_) => EndpointConnectionStatus::Connected,
            Err(error) => EndpointConnectionStatus::from_io_error(&error),
        }
    }

    #[cfg(not(unix))]
    pub(crate) async fn try_connect(&self) -> EndpointConnectionStatus {
        EndpointConnectionStatus::UnsupportedTransport
    }
}

/// Result of attempting to connect to a daemon endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndpointConnectionStatus {
    Connected,
    Missing,
    Stale,
    Unavailable,
    #[cfg(not(unix))]
    UnsupportedTransport,
}

impl EndpointConnectionStatus {
    #[cfg(unix)]
    fn from_io_error(error: &std::io::Error) -> Self {
        match error.kind() {
            ErrorKind::NotFound => Self::Missing,
            ErrorKind::ConnectionRefused => Self::Stale,
            _ => Self::Unavailable,
        }
    }
}

/// Filesystem state observed before connecting to a daemon endpoint.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EndpointPathState {
    Present,
    Missing,
    Unavailable,
}

#[cfg(unix)]
impl EndpointPathState {
    fn inspect(path: &Path) -> Self {
        match path.try_exists() {
            Ok(true) => Self::Present,
            Ok(false) => Self::Missing,
            Err(_) => Self::Unavailable,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use tokio::net::UnixListener;

    use crate::{
        Database,
        connection::{EndpointConnectionStatus, EndpointConnector},
        instance::Instance,
        uds::UdsEndpoint,
    };

    mod missing_path {
        use super::*;

        #[tokio::test]
        async fn reports_missing() {
            let tmp = tempfile::tempdir().unwrap();
            let endpoint = endpoint_at(tmp.path());

            let status = EndpointConnector::new(&endpoint).try_connect().await;

            assert_eq!(status, EndpointConnectionStatus::Missing);
        }
    }

    mod missing_root {
        use super::*;

        #[tokio::test]
        async fn reports_missing() {
            let tmp = tempfile::tempdir().unwrap();
            let db = tmp.path().join("synd.db");
            let instance = Instance::from_database(&Database::sqlite(db)).unwrap();
            let endpoint =
                UdsEndpoint::from_instance_id(&tmp.path().join("runtime"), instance.id());

            let status = EndpointConnector::new(&endpoint).try_connect().await;

            assert_eq!(status, EndpointConnectionStatus::Missing);
        }
    }

    mod active_listener {
        use super::*;

        #[tokio::test]
        async fn reports_connected() {
            let tmp = tempfile::tempdir().unwrap();
            let endpoint = endpoint_at(tmp.path());
            let _listener = UnixListener::bind(endpoint.path()).unwrap();

            let status = EndpointConnector::new(&endpoint).try_connect().await;

            assert_eq!(status, EndpointConnectionStatus::Connected);
        }
    }

    mod orphan_socket {
        use super::*;

        #[tokio::test]
        async fn reports_stale() {
            let tmp = tempfile::tempdir().unwrap();
            let endpoint = endpoint_at(tmp.path());
            let listener = UnixListener::bind(endpoint.path()).unwrap();
            drop(listener);

            let status = EndpointConnector::new(&endpoint).try_connect().await;

            assert_eq!(status, EndpointConnectionStatus::Stale);
        }
    }

    fn endpoint_at(root: &std::path::Path) -> UdsEndpoint {
        let db = root.join("synd.db");
        let instance = Instance::from_database(&Database::sqlite(db)).unwrap();

        UdsEndpoint::from_instance_id(root, instance.id())
    }
}
