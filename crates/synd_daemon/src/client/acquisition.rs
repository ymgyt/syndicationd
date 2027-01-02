use std::{
    path::Path,
    time::{Duration, Instant},
};

use protocol::session::{OpenSessionErrorCode, OpenSessionRequest};
use tokio::time::{sleep, timeout_at};
use tracing::{debug, info};

#[cfg(unix)]
use crate::claim::DaemonClaimLockAcquirer;
use crate::{
    Client, Error, Result, Session,
    client::launch::DaemonHandle,
    placement::PlacementSpec,
    startup::{StartupLock, StartupLockAcquirer, StartupLockAcquisition},
};

use super::State;

const ENDPOINT_WAIT_INTERVAL: Duration = Duration::from_millis(50);

/// One attempt to acquire a session. Only the lock owner may start or replace the daemon.
pub(super) struct Acquisition<'a, State> {
    client: &'a Client,
    deadline: Instant,
    _state: State,
}

pub(super) struct Unlocked;

impl<'a> Acquisition<'a, Unlocked> {
    pub(super) fn new(client: &'a Client) -> Self {
        Self {
            client,
            deadline: Instant::now() + client.acquire_timeout,
            _state: Unlocked,
        }
    }

    pub(super) async fn acquire(self) -> Result<Session> {
        let mut action = DaemonAction::Existing;
        loop {
            // Waiters can open sessions concurrently as soon as a compatible daemon responds.
            if self.probe().await? == State::Running {
                match self.open(action).await {
                    Err(Error::IncompatibleDaemon { .. }) => {}
                    result => return result,
                }
            }
            if let Some(locked) = self.try_lock()? {
                return locked.acquire(action).await;
            }
            self.retry().await;
            action = DaemonAction::Waited;
        }
    }

    fn try_lock(&self) -> Result<Option<Acquisition<'a, StartupLock>>> {
        let path = self.client.placement().startup_lock_path();
        match StartupLockAcquirer::new(path).try_acquire()? {
            StartupLockAcquisition::Acquired(lock) => Ok(Some(Acquisition {
                client: self.client,
                deadline: self.deadline,
                _state: lock,
            })),
            StartupLockAcquisition::AlreadyHeld => Ok(None),
            #[cfg(not(unix))]
            StartupLockAcquisition::UnsupportedTransport => Err(Error::UnsupportedTransport {
                context: "daemon startup lock",
            }),
        }
    }
}

impl Acquisition<'_, StartupLock> {
    async fn acquire(self, mut action: DaemonAction) -> Result<Session> {
        loop {
            // Revalidate under the lock before replacing a daemon.
            if self.probe().await? == State::Running {
                match self.open(action).await {
                    Err(Error::IncompatibleDaemon { .. }) => {
                        self.stop().await?;
                        action = DaemonAction::Replaced;
                    }
                    result => return result,
                }
            }

            // A server holding the claim may still be starting or draining requests.
            #[cfg(unix)]
            if DaemonClaimLockAcquirer::new(self.client.placement().daemon_claim_lock_path())
                .is_held()?
            {
                self.retry().await;
                continue;
            }
            if !matches!(action, DaemonAction::Replaced) {
                action = DaemonAction::Launched;
            }
            return self.launch(action).await;
        }
    }

    async fn stop(&self) -> Result<()> {
        let placement = self.client.placement();
        let suggestion = daemon_stop_suggestion(placement);
        let client = self.client.api_client()?;
        self.check_deadline()?;
        let stopped = timeout_at(self.deadline.into(), async {
            client
                .shutdown_daemon()
                .await
                .map_err(|source| Error::IncompatibleDaemonShutdown {
                    endpoint: placement.endpoint().path().to_path_buf(),
                    suggestion: suggestion.clone(),
                    source: Box::new(source),
                })?;
            self.client.wait_for_shutdown(self.deadline).await
        })
        .await;
        match stopped {
            Err(_) | Ok(Err(Error::EndpointStopTimeout { .. })) => {
                Err(Error::IncompatibleDaemonStopTimeout {
                    endpoint: placement.endpoint().path().to_path_buf(),
                    suggestion,
                })
            }
            Ok(result) => result,
        }
    }

    async fn launch(self, action: DaemonAction) -> Result<Session> {
        let placement = self.client.placement();
        self.check_deadline()?;
        let mut daemon = DaemonHandle::spawn(self.client)?;
        timeout_at(self.deadline.into(), self.wait_connected(&mut daemon))
            .await
            .map_err(|_| Error::DaemonEndpointReadyTimeout {
                endpoint: placement.endpoint().path().to_path_buf(),
                launch: daemon.launch().clone(),
            })??;
        self.open(action).await
    }

    async fn wait_connected(&self, daemon: &mut DaemonHandle) -> Result<()> {
        loop {
            if let Some(status) = daemon.try_wait()? {
                debug!(
                    %status,
                    daemon_launch = ?daemon.launch(),
                    "Daemon exited before endpoint became ready"
                );
                return Err(Error::DaemonExitedBeforeReady {
                    status,
                    launch: daemon.launch().clone(),
                });
            }

            if self.client.probe_state().await? == State::Running {
                return Ok(());
            }
            sleep(ENDPOINT_WAIT_INTERVAL).await;
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum DaemonAction {
    Existing,
    Launched,
    Replaced,
    Waited,
}

impl DaemonAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Existing => "existing",
            Self::Launched => "launched",
            Self::Replaced => "replaced",
            Self::Waited => "waited",
        }
    }
}

impl<S> Acquisition<'_, S> {
    fn timeout(&self) -> Error {
        Error::EndpointReadyTimeout {
            endpoint: self.client.placement().endpoint().path().to_path_buf(),
        }
    }

    fn check_deadline(&self) -> Result<()> {
        if Instant::now() >= self.deadline {
            return Err(self.timeout());
        }
        Ok(())
    }

    async fn retry(&self) {
        sleep(ENDPOINT_WAIT_INTERVAL.min(self.deadline.saturating_duration_since(Instant::now())))
            .await;
    }

    async fn probe(&self) -> Result<State> {
        self.check_deadline()?;
        timeout_at(self.deadline.into(), self.client.probe_state())
            .await
            .map_err(|_| self.timeout())?
    }

    pub(super) async fn open(&self, daemon_action: DaemonAction) -> Result<Session> {
        let daemon = self.client;
        let placement = daemon.placement();
        let endpoint = placement.endpoint().path();
        let client = daemon.api_client()?;
        let request = OpenSessionRequest::new(daemon.required_capabilities.clone());
        self.check_deadline()?;
        let response = timeout_at(self.deadline.into(), client.open_session(request))
            .await
            .map_err(|_| self.timeout())?;
        match response {
            Ok(session) => {
                info!(
                    daemon_action = daemon_action.as_str(),
                    runtime_endpoint = %endpoint.display(),
                    session_id = %session.session_id(),
                    available_capabilities = %session.available_capabilities(),
                    lease_duration_ms = session.lease().duration().as_millis(),
                    "Daemon session acquired"
                );
                Ok(Session::new(
                    client.clone(),
                    session.available_capabilities().clone(),
                    crate::SessionHandle::daemon(
                        client,
                        session.session_id().clone(),
                        session.lease(),
                        #[cfg(test)]
                        daemon.renewal_observer.clone(),
                    ),
                ))
            }
            Err(error) if session_endpoint_missing(&error) => Err(Error::IncompatibleDaemon {
                endpoint: endpoint.to_path_buf(),
                suggestion: daemon_stop_suggestion(placement),
            }),
            Err(client::SyndApiError::OpenSession(response)) => match response.code() {
                OpenSessionErrorCode::MissingCapabilities => {
                    Err(Error::MissingSessionCapabilities {
                        endpoint: endpoint.to_path_buf(),
                        missing_capabilities: response.missing_capabilities().clone(),
                    })
                }
            },
            Err(error) => Err(error.into()),
        }
    }
}

fn session_endpoint_missing(error: &client::SyndApiError) -> bool {
    matches!(
        error,
        client::SyndApiError::HttpStatus {
            status,
            url: Some(url),
        } if status.as_u16() == 404 && url.path() == "/session/open"
    )
}

fn daemon_stop_suggestion(placement: &PlacementSpec) -> String {
    format!(
        "run `synd --sqlite-db {} daemon shutdown` and retry",
        shell_quote(placement.instance().canonical_database_path())
    )
}

fn shell_quote(path: &Path) -> String {
    let value = path.to_string_lossy();
    if value.chars().all(|ch| {
        ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '_' | '-' | '+' | '=' | ':' | '@')
    }) {
        return value.into_owned();
    }

    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        path::{Path, PathBuf},
        time::Duration,
    };

    #[cfg(unix)]
    use std::os::unix::net::UnixListener;

    use crate::{
        Database,
        connection::EndpointConnectionStatus,
        instance::Instance,
        placement::{PlacementRoot, PlacementSpec},
        server,
    };

    use super::{Acquisition, Client, Error};

    mod daemon_stop_suggestion {
        use super::*;

        #[test]
        fn uses_database() {
            let placement = placement();
            let expected_db = placement.instance().canonical_database_path().display();

            assert_eq!(
                super::super::daemon_stop_suggestion(&placement),
                format!("run `synd --sqlite-db {expected_db} daemon shutdown` and retry")
            );
        }
    }

    mod shell_quote {
        use super::*;

        #[test]
        fn quotes_spaces() {
            assert_eq!(
                super::super::shell_quote(Path::new("/tmp/synd db/synd's.db")),
                "'/tmp/synd db/synd'\\''s.db'"
            );
        }
    }

    mod session_endpoint_missing {
        #[test]
        fn detects_open_404() {
            let error = client::SyndApiError::HttpStatus {
                status: 404.try_into().unwrap(),
                url: Some(url::Url::parse("http://localhost/session/open").unwrap()),
            };

            assert!(super::super::session_endpoint_missing(&error));
        }
    }

    #[cfg(unix)]
    mod open {
        use super::*;

        #[tokio::test]
        async fn reports_incompatible() {
            let tmp = tempfile::tempdir().unwrap();
            let client = test_client(tmp.path());
            let placement = client.placement();
            let server = spawn_old_daemon(placement.endpoint().path().to_path_buf());

            let attempt = client.open_session().await;
            assert!(matches!(attempt, Err(Error::IncompatibleDaemon { .. })));
            server.join().unwrap();
        }
    }

    #[cfg(unix)]
    mod incompatible_stop {
        use super::*;
        use core::assert_matches;

        #[tokio::test]
        async fn accepts_stale_socket() {
            let tmp = tempfile::tempdir().unwrap();
            let client = test_client(tmp.path());
            let locked = Acquisition::new(&client).try_lock().unwrap().unwrap();
            let placement = client.placement();
            let server = spawn_old_daemon(placement.endpoint().path().to_path_buf());
            locked.stop().await.unwrap();
            let stopped = crate::connection::EndpointConnector::new(placement.endpoint())
                .try_connect()
                .await;

            assert_matches!(stopped, EndpointConnectionStatus::Stale);
            server.join().unwrap();
        }
    }

    #[cfg(unix)]
    fn test_client(root: &std::path::Path) -> Client {
        let server = server::Config::builder()
            .database(Database::sqlite(root.join("synd.db")))
            .runtime_root(root.join("runtime"))
            .build();
        Client::builder()
            .server(server)
            .request_timeout(Duration::from_secs(2))
            .acquire_timeout(Duration::from_secs(2))
            .build()
            .unwrap()
    }

    fn placement() -> PlacementSpec {
        let tmp = tempfile::tempdir().unwrap();
        let instance =
            Instance::from_database(&Database::sqlite(tmp.path().join("synd.db"))).unwrap();
        PlacementSpec::from_instance(PlacementRoot::from(tmp.path().join("runtime")), instance)
    }

    #[cfg(unix)]
    fn spawn_old_daemon(endpoint: PathBuf) -> std::thread::JoinHandle<()> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let bind_endpoint = endpoint.clone();
        let handle = std::thread::spawn(move || {
            std::fs::create_dir_all(endpoint.parent().unwrap()).unwrap();
            let listener = match UnixListener::bind(&endpoint) {
                Ok(listener) => listener,
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    return;
                }
            };
            ready_tx.send(Ok(())).unwrap();
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0_u8; 4096];
            let len = stream.read(&mut buffer).unwrap();
            let request = String::from_utf8_lossy(&buffer[..len]);
            let response = if request.starts_with("POST /daemon/shutdown ") {
                "HTTP/1.1 204 No Content\r\ncontent-length: 0\r\n\r\n"
            } else if request.starts_with("POST /session/open ") {
                "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n"
            } else {
                "HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\n\r\n"
            };
            stream.write_all(response.as_bytes()).unwrap();
        });

        match ready_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => handle,
            Ok(Err(error)) => panic!(
                "failed to bind old daemon endpoint {}: {error}",
                bind_endpoint.display()
            ),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!(
                "timed out waiting for old daemon endpoint {} to bind",
                bind_endpoint.display()
            ),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!(
                "old daemon thread exited before binding endpoint {}",
                bind_endpoint.display()
            ),
        }
    }
}
