//! Connect to a daemon and manage its lifecycle.

mod acquisition;
mod launch;
mod status;

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use bon::bon;
use protocol::{
    capability,
    session::{OpenSessionErrorCode, OpenSessionRequest},
};
use tokio::time::{sleep, timeout, timeout_at};
use tracing::{info, warn};

#[cfg(unix)]
use crate::claim::{DaemonClaimLock, PidRecord};
use crate::startup::StartupLock;
use crate::{
    CapabilitySet, DaemonSessionConfig, Error, Instance, Result, connection::EndpointConnector,
    server,
};
#[cfg(not(unix))]
use std::convert::Infallible as PidRecord;

use acquisition::Acquisition;

pub use crate::session::Session;
pub use launch::LaunchInfo;
pub use status::{ShutdownResult, State, Status};

const USER_AGENT: &str = concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"));
// Keep local process information available when the API stops responding.
const STATUS_TIMEOUT: Duration = Duration::from_secs(1);
const SHUTDOWN_WAIT_INTERVAL: Duration = Duration::from_millis(50);

/// Controls the daemon for one database, even before it starts.
#[derive(Debug, Clone)]
pub struct Client {
    instance: Instance,
    request_timeout: Duration,
    acquire_timeout: Duration,
    executable: Option<PathBuf>,
    log_file: PathBuf,
    session: DaemonSessionConfig,
    #[cfg(test)]
    pub(crate) renewal_observer: Option<crate::session::SessionRenewalObserver>,
    required_capabilities: CapabilitySet,
}

#[bon]
impl Client {
    /// Resolves the daemon paths without starting the daemon.
    #[builder]
    pub fn new(
        server: server::Config,
        #[builder(into)] executable: Option<PathBuf>,
        #[builder(default = Duration::from_secs(30))] request_timeout: Duration,
        #[builder(default = Duration::from_secs(5))] acquire_timeout: Duration,
        #[builder(default = capability::local_api_capabilities())]
        required_capabilities: CapabilitySet,
    ) -> Result<Self> {
        let instance = Instance::resolve(&server.database, server.runtime_root)?;
        Ok(Self {
            instance,
            request_timeout,
            acquire_timeout,
            executable,
            log_file: server.log_file,
            session: server.session,
            #[cfg(test)]
            renewal_observer: None,
            required_capabilities,
        })
    }

    /// Returns the resolved instance even when the daemon is stopped.
    pub fn instance(&self) -> &Instance {
        &self.instance
    }

    #[cfg(unix)]
    fn api_client(&self) -> Result<client::Client> {
        Ok(client::Client::new_unix(
            self.instance.endpoint(),
            client::ClientOptions::new(self.request_timeout, USER_AGENT),
        )?)
    }

    #[cfg(not(unix))]
    fn api_client(&self) -> Result<client::Client> {
        Err(Error::UnsupportedTransport {
            context: "daemon API transport",
        })
    }

    /// Opens a session on the existing daemon without starting or replacing it.
    /// Returns the connection or session error if the daemon is unavailable or incompatible.
    pub async fn open_session(&self) -> Result<Session> {
        let instance = self.instance();
        let endpoint = instance.endpoint();
        let client = self.api_client()?;
        let request = OpenSessionRequest::new(self.required_capabilities.clone());
        match client.open_session(request).await {
            Ok(session) => {
                info!(
                    runtime_endpoint = %endpoint.display(),
                    session_id = %session.session_id(),
                    available_capabilities = %session.available_capabilities(),
                    lease_duration_ms = session.lease().duration().as_millis(),
                    "Daemon session acquired"
                );
                Ok(Session::from_response(
                    client,
                    &session,
                    #[cfg(test)]
                    self.renewal_observer.clone(),
                ))
            }
            Err(error) if acquisition::session_endpoint_missing(&error) => {
                Err(Error::IncompatibleDaemon {
                    endpoint,
                    suggestion: acquisition::daemon_stop_suggestion(instance),
                })
            }
            Err(client::SyndApiError::OpenSession(response)) => match response.code() {
                OpenSessionErrorCode::ShuttingDown => {
                    Err(client::SyndApiError::OpenSession(response).into())
                }
                OpenSessionErrorCode::MissingCapabilities => {
                    Err(Error::MissingSessionCapabilities {
                        endpoint,
                        missing_capabilities: response.missing_capabilities().clone(),
                    })
                }
            },
            Err(error) => Err(error.into()),
        }
    }

    /// Opens a session, starting or replacing the daemon if needed.
    /// Starting or replacing requires a configured executable supporting `daemon serve`.
    pub async fn acquire_session(&self) -> Result<Session> {
        Acquisition::new(self).acquire().await
    }

    /// Acquires a session and closes it after the operation returns, including on error.
    /// Close failures are logged so the operation's result is preserved.
    pub async fn with_session<T, E>(
        &self,
        operation: impl AsyncFnOnce(&client::Client) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E>
    where
        E: From<Error>,
    {
        let session = self.acquire_session().await?;
        let result = operation(session.client()).await;
        if let Err(error) = session.close().await {
            warn!(%error, "Failed to close daemon session");
        }
        result
    }

    /// Reports daemon status without starting it.
    pub async fn inspect(&self) -> Result<Status> {
        let deadline = Instant::now() + STATUS_TIMEOUT;
        loop {
            let before = self.pid_record()?;
            let response =
                timeout_at(deadline.into(), self.inspect_endpoint(before.is_some())).await;
            let after = self.pid_record()?;
            #[cfg(unix)]
            let pid = after.as_ref().map(PidRecord::pid);
            #[cfg(not(unix))]
            let pid = None;

            if before != after {
                if Instant::now() < deadline {
                    continue;
                }
                return Ok(Status::new(State::NotRunning, self.instance.clone()).with_pid(pid));
            }
            let status = match response {
                Ok(Ok(status)) => status,
                Ok(Err(error)) if pid.is_some() && error.is_daemon_unreachable() => {
                    Status::new(State::Unresponsive, self.instance.clone())
                }
                Ok(Err(error)) => return Err(error),
                Err(_) if pid.is_some() => Status::new(State::Unresponsive, self.instance.clone()),
                Err(_) => {
                    return Err(Error::EndpointReadyTimeout {
                        endpoint: self.instance.endpoint(),
                    });
                }
            };
            return Ok(status.with_pid(pid));
        }
    }

    fn pid_record(&self) -> Result<Option<PidRecord>> {
        #[cfg(unix)]
        {
            PidRecord::open(&self.instance)
        }
        #[cfg(not(unix))]
        {
            Ok(None)
        }
    }

    async fn inspect_endpoint(&self, has_record: bool) -> Result<Status> {
        let state = self.probe_state().await?;
        let instance = self.instance.clone();
        if state == State::NotRunning {
            return Ok(Status::new(state, instance));
        }

        match self.api_client()?.daemon_status().await {
            Ok(status) => Ok(Status::running(instance, status.sessions().clone())),
            Err(error) if !has_record && daemon_status_endpoint_missing(&error) => {
                Ok(Status::new(state, instance))
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Stops the observed daemon and returns a fresh status. A new PID record
    /// published while waiting for the startup lock belongs to a different server.
    pub async fn shutdown(&self) -> Result<ShutdownResult> {
        let record = self.pid_record()?;
        timeout(self.acquire_timeout, async {
            // Serialize the final generation check and request with publication.
            let startup = loop {
                if let Some(lock) = StartupLock::try_acquire(&self.instance)? {
                    break lock;
                }
                sleep(SHUTDOWN_WAIT_INTERVAL).await;
            };
            self.stop(&startup, record.as_ref()).await
        })
        .await
        .map_err(|_| Error::EndpointStopTimeout {
            endpoint: self.instance.endpoint(),
        })??;

        Ok(ShutdownResult::new(self.inspect().await?))
    }

    async fn probe_state(&self) -> Result<State> {
        let endpoint = self.instance.endpoint();
        let connection = EndpointConnector::new(&endpoint).try_connect().await;
        State::from_connection(connection, &endpoint)
    }

    /// Caller holds the startup lock. Retry connection while this server is
    /// starting, but never repeat a request that may have reached the server.
    async fn stop(&self, _startup: &StartupLock, original: Option<&PidRecord>) -> Result<()> {
        let mut sent = false;
        loop {
            let current = self.pid_record()?;
            if current.is_some() && current.as_ref() != original {
                return Ok(());
            }
            if !sent && current.as_ref() == original {
                match self.api_client()?.shutdown_daemon().await {
                    Err(client::SyndApiError::SendRequest(error)) if error.is_connect() => {}
                    // Shutdown can close the connection before returning headers.
                    // In that case only release of the record and socket proves success.
                    Ok(()) | Err(client::SyndApiError::SendRequest(_)) => sent = true,
                    Err(error) => return Err(error.into()),
                }
            }
            if current.is_none() && self.probe_state().await? == State::NotRunning {
                #[cfg(unix)]
                if DaemonClaimLock::is_held(&self.instance)? {
                    sleep(SHUTDOWN_WAIT_INTERVAL).await;
                    continue;
                }
                return Ok(());
            }
            sleep(SHUTDOWN_WAIT_INTERVAL).await;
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
