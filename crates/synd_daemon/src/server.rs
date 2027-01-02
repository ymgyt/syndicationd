//! Serve the local API for one database.
#[cfg(unix)]
use std::{
    io::ErrorKind,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[cfg(test)]
use api::session::DaemonSessionLeasePolicy;
#[cfg(unix)]
use api::{
    dependency::Dependency,
    session::{DaemonSessions, SessionIdIssuer},
};
use api::{serve, session::DaemonSessionConfig, shutdown::Shutdown};
use bon::bon;
#[cfg(unix)]
use protocol::capability;
#[cfg(unix)]
use registry::{FeedRegistry, FeedRegistryConfig, db::Db};

#[cfg(unix)]
use tokio::net::{UnixListener, UnixSocket};
use tracing::{debug, info, warn};

use crate::{Database, Error, Instance, Result};
#[cfg(unix)]
use crate::{
    claim::DaemonClaimOwner,
    connection::{EndpointConnectionStatus, EndpointConnector},
    startup::StartupLock,
};

/// Runs the local API and manages daemon sessions.
#[derive(Debug, Clone)]
pub struct Server {
    config: Config,
}

impl Server {
    pub fn new(config: Config) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub async fn serve(self) -> Result<()> {
        self.serve_inner(false).await
    }

    /// Serve a child launched by the daemon client with a locked file on stdin.
    pub async fn serve_spawned(mut self) -> Result<()> {
        if self.config.session.initial_idle_shutdown_grace().is_none() {
            self.config.session = self
                .config
                .session
                .with_initial_idle_shutdown_grace(api::session::DEFAULT_DAEMON_IDLE_SHUTDOWN_GRACE);
        }
        self.serve_inner(true).await
    }

    async fn serve_inner(self, inherit_startup_lock: bool) -> Result<()> {
        let instance = Instance::resolve(self.config.database(), self.config.runtime_root.clone())?;
        #[cfg(unix)]
        {
            let startup = StartupLock::for_server(&instance, inherit_startup_lock)?;
            let shutdown = Shutdown::manual(|| {});
            // Cancelling the caller requests shutdown. The server task retains
            // the database lock until all of its workers have finished.
            let _cancel_on_drop = shutdown.cancellation_token().drop_guard();
            tokio::spawn(self.serve_unix(instance, startup, shutdown))
                .await
                .map_err(std::io::Error::other)?
        }

        #[cfg(not(unix))]
        {
            Err(crate::Error::UnsupportedTransport {
                context: "daemon service endpoint",
            })
        }
    }

    #[cfg(unix)]
    async fn serve_unix(
        self,
        instance: Instance,
        startup: StartupLock,
        shutdown: Shutdown,
    ) -> Result<()> {
        let started_at = Instant::now();
        let _claim = DaemonClaimOwner::create(&instance)?;
        startup.release()?;
        // Reserve the path before touching SQLite. Connections are accepted
        // only once migrations have completed.
        let bound_endpoint = DaemonEndpointBinder::new(&instance.endpoint())
            .bind()
            .await?;
        let db = Db::migrate_and_open(instance.database()).await?;
        if shutdown.is_shutdown_requested() {
            return Ok(());
        }
        let (listener, endpoint_cleanup) = bound_endpoint.listen()?;
        let (registry, workers) = FeedRegistry::start(
            db,
            FeedRegistryConfig::default(),
            shutdown.cancellation_token(),
        );
        let dependency = Dependency::new(registry, serve::ServeOptions::default());
        let session_config = self.config.session;
        let sessions = DaemonSessions::new(
            capability::local_api_capabilities(),
            session_config,
            SessionIdIssuer::default(),
            Some(shutdown.clone()),
        );
        info!(
            pid = std::process::id(),
            runtime_root = %instance.root().display(),
            runtime_instance_id = %instance.id(),
            database = %instance.database().display(),
            endpoint = %instance.endpoint().display(),
            session_lease_ms = session_config.lease_policy().lease_duration().as_millis(),
            idle_shutdown_grace_ms = session_config.idle_shutdown_grace().as_millis(),
            "Daemon ready"
        );

        // Unlink before requests finish draining. Keep cleanup in this task so it
        // cannot race with Drop or run after the daemon releases its claim.
        let requested = shutdown.cancellation_token();
        let serving = serve::serve_unix(listener, dependency, sessions, shutdown.clone());
        tokio::pin!(serving);
        let result = tokio::select! {
            () = requested.cancelled() => {
                drop(endpoint_cleanup);
                serving.await
            }
            result = &mut serving => result,
        };
        shutdown.shutdown();
        for (id, result) in workers.join().await {
            if let Err(error) = result {
                warn!(worker = id.as_str(), %error, "Registry worker failed");
            }
        }
        result?;
        info!(
            reason = shutdown
                .reason()
                .map_or("unknown", api::shutdown::ShutdownReason::as_str),
            uptime_ms = started_at.elapsed().as_millis(),
            "Daemon stopped"
        );

        Ok(())
    }
}

/// Settings shared by an explicitly served daemon and one started by a client.
#[derive(Debug, Clone)]
pub struct Config {
    pub(crate) database: Database,
    pub(crate) runtime_root: PathBuf,
    pub(crate) log_file: PathBuf,
    pub(crate) session: DaemonSessionConfig,
}

#[bon]
impl Config {
    /// The client redirects the child process's output to `log_file`.
    /// Foreground servers keep the caller's stdout and stderr.
    #[builder]
    pub fn new(
        database: Database,
        #[builder(into)] runtime_root: PathBuf,
        #[builder(into)] log_file: Option<PathBuf>,
        lease_duration: Option<Duration>,
        idle_shutdown_grace: Option<Duration>,
        initial_idle_shutdown_grace: Option<Duration>,
    ) -> Self {
        let mut session = DaemonSessionConfig::default();
        if let Some(duration) = lease_duration {
            session = session.with_lease_duration(duration);
        }
        if let Some(grace) = idle_shutdown_grace {
            session = session.with_idle_shutdown_grace(grace);
        }
        if let Some(grace) = initial_idle_shutdown_grace {
            session = session.with_initial_idle_shutdown_grace(grace);
        }
        Self {
            database,
            log_file: log_file.unwrap_or_else(|| runtime_root.join("daemon.log")),
            runtime_root,
            session,
        }
    }

    pub fn database(&self) -> &Database {
        &self.database
    }

    #[cfg(test)]
    fn with_session_lease_policy(mut self, lease_policy: DaemonSessionLeasePolicy) -> Self {
        self.session = self.session.with_lease_policy(lease_policy);
        self
    }
}

/// Binds the Unix domain socket endpoint for a daemon.
#[cfg(unix)]
struct DaemonEndpointBinder<'a> {
    endpoint: &'a Path,
}

#[cfg(unix)]
impl<'a> DaemonEndpointBinder<'a> {
    fn new(endpoint: &'a Path) -> Self {
        Self { endpoint }
    }

    async fn bind(&self) -> Result<BoundDaemonEndpoint> {
        if let Some(parent) = self.endpoint.parent() {
            std::fs::create_dir_all(parent)?;
        }

        DaemonEndpointCleanup::cleanup_stale_socket(self.endpoint).await?;
        let socket = UnixSocket::new_stream()?;
        socket.bind(self.endpoint)?;
        Ok(BoundDaemonEndpoint {
            socket,
            cleanup: DaemonEndpointCleanup::new(self.endpoint)?,
        })
    }
}

#[cfg(unix)]
struct BoundDaemonEndpoint {
    socket: UnixSocket,
    cleanup: DaemonEndpointCleanup,
}

#[cfg(unix)]
impl BoundDaemonEndpoint {
    fn listen(self) -> Result<(UnixListener, DaemonEndpointCleanup)> {
        Ok((self.socket.listen(1024)?, self.cleanup))
    }
}

/// Owns cleanup of the daemon socket until the server exits.
#[cfg(unix)]
struct DaemonEndpointCleanup {
    path: PathBuf,
    metadata: std::fs::Metadata,
}

#[cfg(unix)]
impl DaemonEndpointCleanup {
    fn new(path: &Path) -> Result<Self> {
        Ok(Self {
            path: path.to_owned(),
            metadata: std::fs::symlink_metadata(path)?,
        })
    }

    fn unlink_if_same(path: &Path, metadata: &std::fs::Metadata) -> Result<()> {
        let Some(current) = Self::socket_metadata(path)? else {
            return Ok(());
        };
        if current.dev() == metadata.dev() && current.ino() == metadata.ino() {
            std::fs::remove_file(path)?;
            debug!(daemon_endpoint = %path.display(), "Removed daemon endpoint");
        }
        Ok(())
    }

    fn socket_metadata(path: &Path) -> Result<Option<std::fs::Metadata>> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_socket() => Ok(Some(metadata)),
            Ok(_) => Err(Error::NonSocketEndpoint {
                path: path.to_owned(),
            }),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    async fn cleanup_stale_socket(path: &Path) -> Result<()> {
        let Some(metadata) = Self::socket_metadata(path)? else {
            return Ok(());
        };
        // Only connection refusal proves the socket is stale. A full backlog
        // can delay a live listener, so bound the probe and leave it alone.
        let connector = EndpointConnector::new(path);
        if let Ok(EndpointConnectionStatus::Stale) =
            tokio::time::timeout(Duration::from_secs(1), connector.try_connect()).await
        {
            Self::unlink_if_same(path, &metadata)?;
        }
        Ok(())
    }
}

#[cfg(unix)]
impl Drop for DaemonEndpointCleanup {
    fn drop(&mut self) {
        if let Err(error) = Self::unlink_if_same(&self.path, &self.metadata) {
            warn!(daemon_endpoint = %self.path.display(), %error, "Failed to clean up daemon endpoint");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };

    use api::session::DaemonSessionLeasePolicy;
    use protocol::session::SessionId;
    use tokio::sync::mpsc;

    use crate::{
        CapabilitySet, Client, Database, Instance, State, session::SessionRenewalObserver,
    };

    use super::{Config, DaemonEndpointBinder, DaemonEndpointCleanup, Server};

    #[cfg(unix)]
    const DAEMON_READY_TIMEOUT: Duration = Duration::from_secs(30);
    #[cfg(unix)]
    const DAEMON_POLL_INTERVAL: Duration = Duration::from_millis(50);

    #[cfg(unix)]
    #[derive(Debug, Default)]
    struct StartedConfig {
        session_lease_policy: Option<DaemonSessionLeasePolicy>,
        renewal_observer: Option<SessionRenewalObserver>,
        required_capabilities: Option<CapabilitySet>,
    }

    #[cfg(unix)]
    impl StartedConfig {
        fn with_session_lease_policy(mut self, lease_policy: DaemonSessionLeasePolicy) -> Self {
            self.session_lease_policy = Some(lease_policy);
            self
        }

        fn with_renewal_observer(mut self, observer: SessionRenewalObserver) -> Self {
            self.renewal_observer = Some(observer);
            self
        }

        fn with_required_capabilities(mut self, capabilities: CapabilitySet) -> Self {
            self.required_capabilities = Some(capabilities);
            self
        }
    }

    #[cfg(unix)]
    struct SessionRenewalProbe {
        renewed: mpsc::UnboundedReceiver<SessionId>,
    }

    #[cfg(unix)]
    impl SessionRenewalProbe {
        fn new() -> (SessionRenewalObserver, Self) {
            let (renewed_tx, renewed_rx) = mpsc::unbounded_channel();

            (
                SessionRenewalObserver::new(renewed_tx),
                Self {
                    renewed: renewed_rx,
                },
            )
        }

        async fn wait_for_renewals(
            &mut self,
            expected_renewals: usize,
            timeout: Duration,
        ) -> Vec<SessionId> {
            tokio::time::timeout(timeout, async {
                let mut renewals = Vec::with_capacity(expected_renewals);
                while renewals.len() < expected_renewals {
                    let session_id = self
                        .renewed
                        .recv()
                        .await
                        .expect("session renewal observer closed before expected renewal");
                    renewals.push(session_id);
                }
                renewals
            })
            .await
            .expect("timed out waiting for session renewals")
        }
    }

    #[cfg(unix)]
    struct StartedDaemon {
        probe: DaemonLifecycleProbe,
        daemon_task: tokio::task::JoinHandle<crate::Result<()>>,
    }

    #[cfg(unix)]
    impl StartedDaemon {
        fn spawn(root: &Path) -> crate::Result<Self> {
            Self::spawn_with_config(root, StartedConfig::default())
        }

        fn spawn_with_config(root: &Path, config: StartedConfig) -> crate::Result<Self> {
            let database = Database::sqlite(root.join("synd.db"));
            let runtime_root = root.join("runtime");
            let mut server = Config::builder()
                .database(database)
                .runtime_root(runtime_root)
                .build();
            if let Some(lease_policy) = config.session_lease_policy {
                server = server.with_session_lease_policy(lease_policy);
            }
            let mut client = Client::builder()
                .server(server.clone())
                .request_timeout(Duration::from_secs(2))
                .acquire_timeout(Duration::from_secs(2))
                .maybe_required_capabilities(config.required_capabilities)
                .build()?;
            client.renewal_observer = config.renewal_observer;
            let daemon = Server::new(server);
            let endpoint = client.instance().endpoint();
            let probe = DaemonLifecycleProbe::new(client, endpoint);
            let daemon_task = tokio::spawn(daemon.serve());

            Ok(Self { probe, daemon_task })
        }

        async fn wait_until_running(&mut self) {
            tokio::select! {
                () = self.probe.wait_until_running() => {}
                result = &mut self.daemon_task => {
                    panic!("daemon serve task finished before readiness: {result:?}");
                }
            }
        }

        async fn shutdown(self) {
            self.probe.shutdown().await;
            tokio::time::timeout(DAEMON_READY_TIMEOUT, self.daemon_task)
                .await
                .unwrap()
                .unwrap()
                .unwrap();

            assert!(!self.probe.endpoint.exists());
        }
    }

    #[cfg(unix)]
    struct DaemonLifecycleProbe {
        client: Client,
        endpoint: PathBuf,
    }

    #[cfg(unix)]
    impl DaemonLifecycleProbe {
        fn new(client: Client, endpoint: PathBuf) -> Self {
            Self { client, endpoint }
        }

        async fn wait_until_running(&self) {
            let deadline = Instant::now() + DAEMON_READY_TIMEOUT;

            loop {
                let last_probe_error = match self.client.inspect().await {
                    Ok(status) if status.state() == State::Running => return,
                    Ok(_) => None,
                    Err(error) => Some(format!("{error:?}")),
                };

                let now = Instant::now();
                assert!(
                    now < deadline,
                    "timed out waiting for daemon to run; last probe error: {last_probe_error:?}",
                );

                tokio::time::sleep(DAEMON_POLL_INTERVAL.min(deadline - now)).await;
            }
        }

        async fn shutdown(&self) {
            let result = self.client.shutdown().await.unwrap();

            assert_eq!(result.status().state(), State::NotRunning);
            assert_eq!(
                result.status().instance().endpoint(),
                self.endpoint.as_path()
            );
        }
    }

    #[cfg(unix)]
    mod shutdown {
        use super::*;

        #[tokio::test]
        async fn stops_endpoint() -> crate::Result<()> {
            let tmp = tempfile::tempdir()?;
            let mut daemon = StartedDaemon::spawn(tmp.path())?;

            daemon.wait_until_running().await;
            daemon.shutdown().await;
            Ok(())
        }
    }

    #[cfg(unix)]
    mod session {
        use super::*;

        mod lifecycle {
            use super::*;

            #[tokio::test]
            async fn accepts_and_closes() -> crate::Result<()> {
                let tmp = tempfile::tempdir()?;
                let mut daemon = StartedDaemon::spawn(tmp.path())?;

                daemon.wait_until_running().await;
                let session = daemon.probe.client.open_session().await?;
                assert_eq!(
                    session.available_capabilities(),
                    &protocol::capability::local_api_capabilities()
                );
                session.close().await?;

                daemon.shutdown().await;
                Ok(())
            }
        }

        mod required_capabilities {
            use super::*;

            #[tokio::test]
            async fn rejects_missing() -> crate::Result<()> {
                let tmp = tempfile::tempdir()?;
                let missing_capabilities = CapabilitySet::new(["test.missing"]);
                let mut daemon = StartedDaemon::spawn_with_config(
                    tmp.path(),
                    StartedConfig::default()
                        .with_required_capabilities(missing_capabilities.clone()),
                )?;

                daemon.wait_until_running().await;
                let unexpected = match daemon.probe.client.open_session().await {
                    Err(crate::Error::MissingSessionCapabilities {
                        missing_capabilities: actual,
                        ..
                    }) => {
                        assert_eq!(actual, missing_capabilities);
                        None
                    }
                    Err(error) => Some(format!("unexpected open_session error: {error:?}")),
                    Ok(session) => {
                        session.close().await?;
                        Some("session unexpectedly opened".to_owned())
                    }
                };

                daemon.shutdown().await;
                if let Some(message) = unexpected {
                    panic!("{message}");
                }

                Ok(())
            }
        }

        mod lease {
            use super::*;

            #[tokio::test]
            async fn renews() -> crate::Result<()> {
                let tmp = tempfile::tempdir()?;
                let lease_policy = DaemonSessionLeasePolicy::new(
                    Duration::from_secs(2),
                    Duration::from_millis(200),
                );
                let (observer, mut renewal_probe) = SessionRenewalProbe::new();
                let mut daemon = StartedDaemon::spawn_with_config(
                    tmp.path(),
                    StartedConfig::default()
                        .with_session_lease_policy(lease_policy)
                        .with_renewal_observer(observer),
                )?;

                daemon.wait_until_running().await;
                let session = daemon.probe.client.open_session().await?;
                let renewed_session_ids = renewal_probe
                    .wait_for_renewals(4, Duration::from_secs(8))
                    .await;
                let first_session_id = &renewed_session_ids[0];

                assert!(
                    renewed_session_ids
                        .iter()
                        .all(|session_id| session_id == first_session_id)
                );
                session.close().await?;

                daemon.shutdown().await;
                Ok(())
            }
        }
    }

    #[cfg(unix)]
    mod endpoint_binding {
        use super::*;

        #[tokio::test]
        async fn replaces_stale_socket() {
            let tmp = tempfile::tempdir().unwrap();
            let endpoint = Instance::resolve(
                &Database::sqlite(tmp.path().join("synd.db")),
                tmp.path().to_owned(),
            )
            .unwrap()
            .endpoint();
            drop(std::os::unix::net::UnixListener::bind(&endpoint).unwrap());

            let _bound = DaemonEndpointBinder::new(&endpoint)
                .bind()
                .await
                .unwrap()
                .listen()
                .unwrap();
            assert!(std::os::unix::net::UnixStream::connect(&endpoint).is_ok());
        }

        #[tokio::test]
        async fn refuses_non_socket_file() {
            let tmp = tempfile::tempdir().unwrap();
            let endpoint = Instance::resolve(
                &Database::sqlite(tmp.path().join("synd.db")),
                tmp.path().to_owned(),
            )
            .unwrap()
            .endpoint();
            std::fs::write(&endpoint, "").unwrap();

            assert!(matches!(
                DaemonEndpointBinder::new(&endpoint).bind().await,
                Err(crate::Error::NonSocketEndpoint { .. })
            ));
            assert!(endpoint.exists());
        }

        #[tokio::test]
        async fn creates_parent_dir() {
            let tmp = tempfile::tempdir().unwrap();
            let endpoint = Instance::resolve(
                &Database::sqlite(tmp.path().join("synd.db")),
                tmp.path().join("runtime"),
            )
            .unwrap()
            .endpoint();

            let _bound_endpoint = DaemonEndpointBinder::new(&endpoint).bind().await.unwrap();

            assert!(endpoint.exists());
        }
    }

    #[cfg(unix)]
    mod endpoint_cleanup {
        use super::*;

        mod stale_socket {
            use super::*;

            #[tokio::test]
            async fn removes_socket() {
                let tmp = tempfile::tempdir().unwrap();
                let endpoint = Instance::resolve(
                    &Database::sqlite(tmp.path().join("synd.db")),
                    tmp.path().to_owned(),
                )
                .unwrap()
                .endpoint();
                let bound_endpoint = DaemonEndpointBinder::new(&endpoint).bind().await.unwrap();
                let (listener, cleanup) = bound_endpoint.listen().unwrap();

                drop(listener);
                DaemonEndpointCleanup::cleanup_stale_socket(&cleanup.path)
                    .await
                    .unwrap();

                assert!(!endpoint.exists());
            }

            #[tokio::test]
            async fn keeps_connected_socket() {
                let tmp = tempfile::tempdir().unwrap();
                let endpoint = Instance::resolve(
                    &Database::sqlite(tmp.path().join("synd.db")),
                    tmp.path().to_owned(),
                )
                .unwrap()
                .endpoint();
                let bound_endpoint = DaemonEndpointBinder::new(&endpoint).bind().await.unwrap();
                let (listener, cleanup) = bound_endpoint.listen().unwrap();

                drop(listener);
                std::fs::remove_file(&endpoint).unwrap();
                let _replacement = std::os::unix::net::UnixListener::bind(&endpoint).unwrap();
                DaemonEndpointCleanup::cleanup_stale_socket(&cleanup.path)
                    .await
                    .unwrap();

                assert!(endpoint.exists());
            }

            #[tokio::test]
            async fn refuses_non_socket_file() {
                let tmp = tempfile::tempdir().unwrap();
                let endpoint = Instance::resolve(
                    &Database::sqlite(tmp.path().join("synd.db")),
                    tmp.path().to_owned(),
                )
                .unwrap()
                .endpoint();
                let bound_endpoint = DaemonEndpointBinder::new(&endpoint).bind().await.unwrap();
                let (listener, cleanup) = bound_endpoint.listen().unwrap();

                drop(listener);
                std::fs::remove_file(&endpoint).unwrap();
                std::fs::write(&endpoint, "").unwrap();
                let error = DaemonEndpointCleanup::cleanup_stale_socket(&cleanup.path)
                    .await
                    .unwrap_err();

                assert!(error.to_string().contains("non-socket daemon endpoint"));
                assert!(endpoint.exists());
            }
        }

        mod shutdown {
            use super::*;

            #[tokio::test]
            async fn removes_socket() {
                let tmp = tempfile::tempdir().unwrap();
                let endpoint = Instance::resolve(
                    &Database::sqlite(tmp.path().join("synd.db")),
                    tmp.path().to_owned(),
                )
                .unwrap()
                .endpoint();
                let bound_endpoint = DaemonEndpointBinder::new(&endpoint).bind().await.unwrap();
                let (_listener, cleanup) = bound_endpoint.listen().unwrap();

                drop(cleanup);

                assert!(!endpoint.exists());
            }
        }
    }
}
