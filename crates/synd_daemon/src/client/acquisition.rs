use std::{
    path::Path,
    process::ExitStatus,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::unix::fs::FileTypeExt;

use protocol::session::{OpenSessionErrorCode, OpenSessionErrorResponse, OpenSessionRequest};
use tokio::time::sleep;
use tracing::{debug, info};

use crate::{
    Client, Error, Result, Session,
    client::launch::{DaemonHandle, DaemonLauncher},
    connection::{RuntimeEndpointConnectionStatus, RuntimeEndpointConnector},
    placement::PlacementSpec,
    startup::{StartupLock, StartupLockAcquirer, StartupLockAcquisition},
};

const ENDPOINT_WAIT_INTERVAL: Duration = Duration::from_millis(50);

/// One attempt to acquire a session. Only the lock owner may start or replace the daemon.
pub(super) struct Acquisition<'a, State> {
    client: &'a Client,
    _state: State,
}

pub(super) struct Unlocked;

impl<'a> Acquisition<'a, Unlocked> {
    pub(super) fn new(client: &'a Client) -> Self {
        Self {
            client,
            _state: Unlocked,
        }
    }

    pub(super) async fn acquire(self) -> Result<Session> {
        let placement = self.client.placement();
        let endpoint = Endpoint::probe(placement.clone()).await;
        endpoint.trace("Resolved runtime session acquisition state");

        match endpoint {
            Endpoint::Connected(connected) => {
                if let SessionAttempt::Opened(session) =
                    connected.open(self.client, DaemonAction::Existing).await?
                {
                    return Ok(*session);
                }
            }
            Endpoint::Missing(_) | Endpoint::Stale(_) => {}
            Endpoint::Unavailable(unavailable) => return unavailable.fail("runtime endpoint"),
            #[cfg(not(unix))]
            Endpoint::Unsupported(unsupported) => return unsupported.fail("runtime endpoint"),
        }

        match self.try_lock()? {
            Some(locked) => locked.acquire().await,
            None => self.wait_for_session().await,
        }
    }

    fn try_lock(&self) -> Result<Option<Acquisition<'a, StartupLock>>> {
        let path = self.client.placement().startup_lock_path();
        match StartupLockAcquirer::new(path).try_acquire()? {
            StartupLockAcquisition::Acquired(lock) => Ok(Some(Acquisition {
                client: self.client,
                _state: lock,
            })),
            StartupLockAcquisition::AlreadyHeld => Ok(None),
            #[cfg(not(unix))]
            StartupLockAcquisition::UnsupportedTransport => Err(Error::UnsupportedTransport {
                context: "runtime startup lock",
            }),
        }
    }

    async fn wait_for_session(self) -> Result<Session> {
        let connected = wait_connected(
            self.client.placement().clone(),
            self.client.session.acquire_timeout(),
            EndpointReadyWaitDaemon::External,
        )
        .await?;
        match connected.open(self.client, DaemonAction::Waited).await? {
            SessionAttempt::Opened(session) => Ok(*session),
            SessionAttempt::Incompatible(incompatible) => incompatible.fail(),
        }
    }
}

impl Acquisition<'_, StartupLock> {
    async fn acquire(self) -> Result<Session> {
        // Another client may have replaced the daemon before we acquired the lock.
        let endpoint = Endpoint::probe(self.client.placement().clone()).await;
        endpoint.trace("Resolved runtime session acquisition state after startup lock");

        match endpoint {
            Endpoint::Connected(connected) => {
                match connected.open(self.client, DaemonAction::Existing).await? {
                    SessionAttempt::Opened(session) => Ok(*session),
                    SessionAttempt::Incompatible(_) => self.replace().await,
                }
            }
            Endpoint::Missing(_) => self.launch(DaemonAction::Launched).await,
            Endpoint::Stale(_) => {
                self.cleanup()?;
                self.launch(DaemonAction::Recovered).await
            }
            Endpoint::Unavailable(unavailable) => unavailable.fail("runtime endpoint"),
            #[cfg(not(unix))]
            Endpoint::Unsupported(unsupported) => unsupported.fail("runtime endpoint"),
        }
    }

    async fn replace(&self) -> Result<Session> {
        if let Stopped::Stale = self.stop().await? {
            self.cleanup()?;
        }
        self.launch(DaemonAction::Replaced).await
    }

    async fn stop(&self) -> Result<Stopped> {
        let placement = self.client.placement();
        let suggestion = daemon_stop_suggestion(placement);
        let client = self.client.api_client()?;
        client.shutdown_daemon().await.map_err(|source| {
            Error::IncompatibleRuntimeDaemonShutdown {
                endpoint: placement.endpoint().path().to_path_buf(),
                suggestion: suggestion.clone(),
                source: Box::new(source),
            }
        })?;

        match wait_stopped(placement.clone(), self.client.session.acquire_timeout()).await {
            Ok(stopped) => Ok(stopped),
            Err(Error::EndpointStopTimeout { .. }) => {
                Err(Error::IncompatibleRuntimeDaemonStopTimeout {
                    endpoint: placement.endpoint().path().to_path_buf(),
                    suggestion,
                })
            }
            Err(error) => Err(error),
        }
    }

    fn cleanup(&self) -> Result<()> {
        #[cfg(unix)]
        {
            let endpoint_path = self.client.placement().endpoint().path();
            match std::fs::symlink_metadata(endpoint_path) {
                Ok(metadata) if metadata.file_type().is_socket() => {
                    std::fs::remove_file(endpoint_path)?;
                    info!(
                        runtime_endpoint = %endpoint_path.display(),
                        "Removed stale runtime endpoint"
                    );
                }
                Ok(_) => {
                    return Err(Error::NonSocketEndpoint {
                        path: endpoint_path.to_path_buf(),
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }

            Ok(())
        }

        #[cfg(not(unix))]
        {
            let _ = self;

            Err(Error::UnsupportedTransport {
                context: "recovering stale runtime endpoint",
            })
        }
    }

    async fn launch(&self, daemon_action: DaemonAction) -> Result<Session> {
        let mut daemon_handle =
            DaemonLauncher::new(&self.client.launch, self.client.placement().clone()).launch()?;
        let connected = wait_connected(
            self.client.placement().clone(),
            self.client.session.acquire_timeout(),
            EndpointReadyWaitDaemon::Launched(&mut daemon_handle),
        )
        .await?;
        daemon_handle.reap_in_background();

        match connected.open(self.client, daemon_action).await? {
            SessionAttempt::Opened(session) => Ok(*session),
            SessionAttempt::Incompatible(incompatible) => incompatible.fail(),
        }
    }
}

#[derive(Debug, Clone)]
enum Endpoint {
    Connected(Connected),
    Missing(PlacementSpec),
    Stale(PlacementSpec),
    Unavailable(Unavailable),
    #[cfg(not(unix))]
    Unsupported(UnsupportedEndpoint),
}

impl Endpoint {
    async fn probe(placement: PlacementSpec) -> Self {
        let connection = RuntimeEndpointConnector::new(placement.endpoint())
            .try_connect()
            .await;

        Self::from_connection(placement, connection)
    }

    fn from_connection(
        placement: PlacementSpec,
        connection: RuntimeEndpointConnectionStatus,
    ) -> Self {
        match connection {
            RuntimeEndpointConnectionStatus::Connected => Self::Connected(Connected { placement }),
            RuntimeEndpointConnectionStatus::Missing => Self::Missing(placement),
            RuntimeEndpointConnectionStatus::Stale => Self::Stale(placement),
            RuntimeEndpointConnectionStatus::Unavailable => {
                Self::Unavailable(Unavailable { placement })
            }
            #[cfg(not(unix))]
            RuntimeEndpointConnectionStatus::UnsupportedTransport => {
                Self::Unsupported(UnsupportedEndpoint { placement })
            }
        }
    }

    fn trace(&self, message: &'static str) {
        let placement = self.placement();
        debug!(
            runtime_root = %placement.root().path().display(),
            runtime_instance_id = %placement.instance().id(),
            runtime_database = %placement.instance().canonical_database_path().display(),
            runtime_endpoint = %placement.endpoint().path().display(),
            runtime_startup_lock = %placement.startup_lock_path().path().display(),
            runtime_endpoint_state = self.name(),
            message
        );
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Connected(_) => "connected",
            Self::Missing(_) => "missing",
            Self::Stale(_) => "stale",
            Self::Unavailable(_) => "unavailable",
            #[cfg(not(unix))]
            Self::Unsupported(_) => "unsupported",
        }
    }

    fn placement(&self) -> &PlacementSpec {
        match self {
            Self::Connected(state) => &state.placement,
            Self::Missing(placement) | Self::Stale(placement) => placement,
            Self::Unavailable(state) => &state.placement,
            #[cfg(not(unix))]
            Self::Unsupported(state) => &state.placement,
        }
    }
}

#[derive(Debug, Clone)]
struct Connected {
    placement: PlacementSpec,
}

#[derive(Debug, Clone, Copy)]
enum DaemonAction {
    Existing,
    Launched,
    Recovered,
    Replaced,
    Waited,
}

impl DaemonAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Existing => "existing",
            Self::Launched => "launched",
            Self::Recovered => "recovered",
            Self::Replaced => "replaced",
            Self::Waited => "waited",
        }
    }
}

impl Connected {
    async fn open(self, daemon: &Client, daemon_action: DaemonAction) -> Result<SessionAttempt> {
        let client = daemon.api_client()?;
        let required_capabilities = daemon.requirements.required_capabilities().clone();
        debug!(
            runtime_endpoint = %self.placement.endpoint().path().display(),
            required_capabilities = %required_capabilities,
            "Opening daemon session"
        );
        match client
            .open_session(OpenSessionRequest::new(required_capabilities))
            .await
        {
            Ok(session) => {
                info!(
                    daemon_action = daemon_action.as_str(),
                    runtime_endpoint = %self.placement.endpoint().path().display(),
                    session_id = %session.session_id(),
                    available_capabilities = %session.available_capabilities(),
                    lease_duration_ms = session.lease().duration().as_millis(),
                    "Runtime session acquired"
                );
                Ok(SessionAttempt::Opened(Box::new(Session::new(
                    client.clone(),
                    session.available_capabilities().clone(),
                    {
                        #[cfg(not(test))]
                        {
                            crate::SessionHandle::daemon(
                                client,
                                session.session_id().clone(),
                                session.lease(),
                            )
                        }
                        #[cfg(test)]
                        {
                            crate::SessionHandle::daemon(
                                client,
                                session.session_id().clone(),
                                session.lease(),
                                daemon.session.renewal_observer(),
                            )
                        }
                    },
                ))))
            }
            Err(error) => match SessionOpenFailure::from_error(self.placement, error) {
                SessionOpenFailure::MissingEndpoint(incompatible) => {
                    Ok(SessionAttempt::Incompatible(incompatible))
                }
                SessionOpenFailure::Rejected(rejected) => rejected.fail(),
                SessionOpenFailure::Client(error) => Err(error.into()),
            },
        }
    }
}

#[derive(Debug, Clone)]
struct Unavailable {
    placement: PlacementSpec,
}

impl Unavailable {
    fn fail<T>(self, context: &'static str) -> Result<T> {
        debug!(
            runtime_endpoint = %self.placement.endpoint().path().display(),
            context,
            "Runtime endpoint is unavailable"
        );
        Err(Error::EndpointUnavailable {
            context,
            endpoint: self.placement.endpoint().path().to_path_buf(),
        })
    }
}

#[cfg(not(unix))]
#[derive(Debug, Clone)]
struct UnsupportedEndpoint {
    placement: PlacementSpec,
}

#[cfg(not(unix))]
impl UnsupportedEndpoint {
    fn fail<T>(self, context: &'static str) -> Result<T> {
        debug!(
            runtime_endpoint = %self.placement.endpoint().path().display(),
            context,
            "Runtime endpoint transport is unsupported"
        );

        Err(Error::UnsupportedTransport { context })
    }
}

enum SessionAttempt {
    Opened(Box<Session>),
    Incompatible(Incompatible),
}

impl std::fmt::Debug for SessionAttempt {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Opened(_) => formatter.debug_tuple("Opened").field(&"<session>").finish(),
            Self::Incompatible(incompatible) => formatter
                .debug_tuple("Incompatible")
                .field(incompatible)
                .finish(),
        }
    }
}

#[derive(Debug)]
enum SessionOpenFailure {
    MissingEndpoint(Incompatible),
    Rejected(SessionOpenRejection),
    Client(client::SyndApiError),
}

impl SessionOpenFailure {
    fn from_error(placement: PlacementSpec, error: client::SyndApiError) -> Self {
        if session_endpoint_missing(&error) {
            debug!(
                runtime_endpoint = %placement.endpoint().path().display(),
                "Daemon does not expose session open endpoint"
            );
            return Self::MissingEndpoint(Incompatible { placement });
        }

        match error {
            client::SyndApiError::OpenSession(response) => Self::Rejected(SessionOpenRejection {
                placement,
                response,
            }),
            error => Self::Client(error),
        }
    }
}

#[derive(Debug, Clone)]
struct SessionOpenRejection {
    placement: PlacementSpec,
    response: OpenSessionErrorResponse,
}

impl SessionOpenRejection {
    fn fail<T>(self) -> Result<T> {
        match self.response.code() {
            OpenSessionErrorCode::MissingCapabilities => {
                let missing_capabilities = self.response.missing_capabilities().clone();
                debug!(
                    runtime_endpoint = %self.placement.endpoint().path().display(),
                    missing_capabilities = %missing_capabilities,
                    "Daemon rejected session open because required capabilities are missing"
                );
                Err(Error::MissingSessionCapabilities {
                    endpoint: self.placement.endpoint().path().to_path_buf(),
                    missing_capabilities,
                })
            }
        }
    }
}

#[derive(Debug, Clone)]
struct Incompatible {
    placement: PlacementSpec,
}

impl Incompatible {
    fn fail<T>(self) -> Result<T> {
        let suggestion = daemon_stop_suggestion(&self.placement);
        debug!(
            runtime_endpoint = %self.placement.endpoint().path().display(),
            suggestion = %suggestion,
            "Runtime daemon is incompatible"
        );
        Err(Error::IncompatibleRuntimeDaemon {
            endpoint: self.placement.endpoint().path().to_path_buf(),
            suggestion,
        })
    }
}

#[derive(Debug)]
enum Stopped {
    Missing,
    Stale,
}

async fn wait_connected(
    placement: PlacementSpec,
    timeout: Duration,
    mut daemon: EndpointReadyWaitDaemon<'_>,
) -> Result<Connected> {
    let deadline = Instant::now() + timeout;

    loop {
        if let Some(exited) = daemon.try_exited()? {
            debug!(
                status = %exited.status,
                daemon_launch = ?exited.launch,
                "Daemon exited before endpoint became ready"
            );
            return Err(Error::DaemonExitedBeforeReady {
                status: exited.status,
                launch: exited.launch,
            });
        }

        let endpoint = Endpoint::probe(placement.clone()).await;
        if let Endpoint::Connected(connected) = endpoint {
            return Ok(connected);
        }

        let now = Instant::now();
        if now >= deadline {
            return Err(daemon.timeout_error(&placement));
        }

        debug!(
            runtime_endpoint = %placement.endpoint().path().display(),
            runtime_endpoint_state = endpoint.name(),
            "Waiting for daemon endpoint"
        );
        sleep(ENDPOINT_WAIT_INTERVAL.min(deadline - now)).await;
    }
}

enum EndpointReadyWaitDaemon<'a> {
    Launched(&'a mut DaemonHandle),
    External,
}

impl EndpointReadyWaitDaemon<'_> {
    fn try_exited(&mut self) -> Result<Option<ExitedDaemon>> {
        match self {
            Self::Launched(handle) => {
                let status = handle.try_wait()?;
                Ok(status.map(|status| ExitedDaemon {
                    status,
                    launch: handle.launch().clone(),
                }))
            }
            Self::External => Ok(None),
        }
    }

    fn timeout_error(&self, placement: &PlacementSpec) -> Error {
        let endpoint = placement.endpoint().path().to_path_buf();
        match self {
            Self::Launched(handle) => Error::DaemonEndpointReadyTimeout {
                endpoint,
                launch: handle.launch().clone(),
            },
            Self::External => Error::EndpointReadyTimeout { endpoint },
        }
    }
}

struct ExitedDaemon {
    status: ExitStatus,
    launch: crate::LaunchInfo,
}

async fn wait_stopped(placement: PlacementSpec, timeout: Duration) -> Result<Stopped> {
    let deadline = Instant::now() + timeout;

    loop {
        match Endpoint::probe(placement.clone()).await {
            Endpoint::Missing(_) => return Ok(Stopped::Missing),
            Endpoint::Stale(_) => return Ok(Stopped::Stale),
            Endpoint::Connected(_) => {}
            Endpoint::Unavailable(unavailable) => return unavailable.fail("runtime endpoint"),
            #[cfg(not(unix))]
            Endpoint::Unsupported(unsupported) => return unsupported.fail("runtime endpoint"),
        }

        let now = Instant::now();
        if now >= deadline {
            return Err(Error::EndpointStopTimeout {
                endpoint: placement.endpoint().path().to_path_buf(),
            });
        }

        sleep(ENDPOINT_WAIT_INTERVAL.min(deadline - now)).await;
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
        ApiClientConfig, LaunchConfig, RuntimeDatabase, SessionConfig,
        connection::RuntimeEndpointConnectionStatus,
        instance::RuntimeInstance,
        placement::{PlacementRoot, PlacementSpec},
    };

    use super::{Acquisition, Client, Connected, DaemonAction, Endpoint, SessionAttempt, Stopped};

    mod endpoint_state {
        use super::*;

        #[test]
        fn from_connection() {
            let cases = [
                (RuntimeEndpointConnectionStatus::Connected, "connected"),
                (RuntimeEndpointConnectionStatus::Missing, "missing"),
                (RuntimeEndpointConnectionStatus::Stale, "stale"),
                (RuntimeEndpointConnectionStatus::Unavailable, "unavailable"),
            ];

            for (connection, expected) in cases {
                let endpoint = Endpoint::from_connection(placement(), connection);

                assert_eq!(endpoint.name(), expected);
            }

            #[cfg(not(unix))]
            {
                let endpoint = Endpoint::from_connection(
                    placement(),
                    RuntimeEndpointConnectionStatus::UnsupportedTransport,
                );

                assert_eq!(endpoint.name(), "unsupported");
            }
        }
    }

    mod daemon_stop_suggestion {
        use super::*;

        #[test]
        fn uses_runtime_database() {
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
    mod connected_open {
        use super::*;
        use core::assert_matches;

        #[tokio::test]
        async fn reports_incompatible() {
            let tmp = tempfile::tempdir().unwrap();
            let client = test_client(tmp.path());
            let placement = client.placement();
            let server = spawn_old_daemon(placement.endpoint().path().to_path_buf());

            let attempt = Connected {
                placement: placement.clone(),
            }
            .open(&client, DaemonAction::Existing)
            .await
            .unwrap();

            assert_matches!(attempt, SessionAttempt::Incompatible(_));
            server.join().unwrap();
        }
    }

    #[cfg(unix)]
    mod incompatible_stop {
        use super::*;
        use core::assert_matches;

        #[tokio::test]
        async fn returns_stale() {
            let tmp = tempfile::tempdir().unwrap();
            let client = test_client(tmp.path());
            let locked = Acquisition::new(&client).try_lock().unwrap().unwrap();
            let placement = client.placement();
            let server = spawn_old_daemon(placement.endpoint().path().to_path_buf());
            let stopped = locked.stop().await.unwrap();

            assert_matches!(stopped, Stopped::Stale);
            server.join().unwrap();
        }
    }

    #[cfg(unix)]
    mod stale_endpoint_recovery {
        use super::*;

        #[test]
        fn removes_socket_file() {
            let tmp = tempfile::tempdir().unwrap();
            let client = test_client(tmp.path());
            let locked = Acquisition::new(&client).try_lock().unwrap().unwrap();
            let placement = client.placement();
            let endpoint = placement.endpoint().path().to_path_buf();
            std::fs::create_dir_all(endpoint.parent().unwrap()).unwrap();
            let listener = UnixListener::bind(&endpoint).unwrap();
            drop(listener);

            locked.cleanup().unwrap();

            assert!(!endpoint.exists());
        }

        #[test]
        fn refuses_non_socket_file() {
            let tmp = tempfile::tempdir().unwrap();
            let client = test_client(tmp.path());
            let locked = Acquisition::new(&client).try_lock().unwrap().unwrap();
            let placement = client.placement();
            let endpoint = placement.endpoint().path().to_path_buf();
            std::fs::create_dir_all(endpoint.parent().unwrap()).unwrap();
            std::fs::write(&endpoint, "").unwrap();

            let error = locked.cleanup().unwrap_err();

            assert!(error.to_string().contains("non-socket runtime endpoint"));
            assert!(endpoint.exists());
        }
    }

    #[cfg(unix)]
    fn test_client(root: &std::path::Path) -> Client {
        Client::builder()
            .database(&RuntimeDatabase::sqlite(root.join("synd.db")))
            .runtime_root(root.join("runtime"))
            .launch(LaunchConfig::current(root.join("daemon.log")))
            .api(ApiClientConfig::new(
                Duration::from_secs(2),
                "synd-daemon-test",
            ))
            .session(SessionConfig::new(Duration::from_secs(2)))
            .build()
            .unwrap()
    }

    fn placement() -> PlacementSpec {
        let tmp = tempfile::tempdir().unwrap();
        let instance =
            RuntimeInstance::from_database(&RuntimeDatabase::sqlite(tmp.path().join("synd.db")))
                .unwrap();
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
