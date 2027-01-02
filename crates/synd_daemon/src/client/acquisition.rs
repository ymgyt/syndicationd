use std::{
    path::Path,
    time::{Duration, Instant},
};

use tokio::time::{sleep, timeout_at};
use tracing::debug;

#[cfg(unix)]
use crate::claim::DaemonClaimLock;
use crate::{
    Client, Error, Instance, Result, Session, client::launch::DaemonHandle, startup::StartupLock,
};

use super::{PidRecord, State};

const ENDPOINT_WAIT_INTERVAL: Duration = Duration::from_millis(50);

/// One attempt to acquire a session. Only the lock owner may start or replace the daemon.
pub(super) struct Acquisition<'a, State> {
    client: &'a Client,
    deadline: Instant,
    state: State,
}

pub(super) struct Unlocked;

impl<'a> Acquisition<'a, Unlocked> {
    pub(super) fn new(client: &'a Client) -> Self {
        Self {
            client,
            deadline: Instant::now() + client.acquire_timeout,
            state: Unlocked,
        }
    }

    pub(super) async fn acquire(self) -> Result<Session> {
        loop {
            // Waiters can open sessions concurrently as soon as a compatible daemon responds.
            if self.probe().await? == State::Running {
                match self.open().await {
                    Err(Error::IncompatibleDaemon { .. }) if self.client.executable.is_some() => {}
                    Err(error)
                        if error.can_retry_session_open() && self.client.executable.is_some() => {}
                    result => return result,
                }
            }
            if self.client.executable.is_none() {
                return Err(Error::DaemonExecutableRequired);
            }
            if let Some(locked) = self.try_lock()? {
                match locked.acquire().await {
                    Err(error) if error.can_retry_session_open() => {}
                    result => return result,
                }
            }
            self.retry().await;
        }
    }

    fn try_lock(&self) -> Result<Option<Acquisition<'a, StartupLock>>> {
        Ok(
            StartupLock::try_acquire(self.client.instance())?.map(|lock| Acquisition {
                client: self.client,
                deadline: self.deadline,
                state: lock,
            }),
        )
    }
}

impl Acquisition<'_, StartupLock> {
    async fn acquire(self) -> Result<Session> {
        loop {
            // Revalidate under the lock before replacing a daemon.
            if self.probe().await? == State::Running {
                let record = self.client.pid_record()?;
                match self.open().await {
                    Err(error) if error.can_retry_session_open() => {
                        self.retry().await;
                        continue;
                    }
                    Err(Error::IncompatibleDaemon { .. }) => {
                        debug!("Stopping incompatible daemon before replacement");
                        self.stop(record.as_ref()).await?;
                        continue;
                    }
                    result => return result,
                }
            }

            // A server holding the claim may still be starting or draining requests.
            #[cfg(unix)]
            if DaemonClaimLock::is_held(self.client.instance())? {
                self.retry().await;
                continue;
            }
            return self.launch().await;
        }
    }

    async fn stop(&self, record: Option<&PidRecord>) -> Result<()> {
        let instance = self.client.instance();
        let suggestion = daemon_stop_suggestion(instance);
        self.check_deadline()?;
        match timeout_at(self.deadline.into(), self.client.stop(&self.state, record)).await {
            Err(_) => Err(Error::IncompatibleDaemonStopTimeout {
                endpoint: instance.endpoint(),
                suggestion,
            }),
            Ok(Err(Error::Api(source))) => Err(Error::IncompatibleDaemonShutdown {
                endpoint: instance.endpoint(),
                suggestion,
                source,
            }),
            Ok(result) => result,
        }
    }

    async fn launch(self) -> Result<Session> {
        let instance = self.client.instance();
        self.check_deadline()?;
        let mut daemon = DaemonHandle::spawn(self.client, self.state)?;
        let waiting = Acquisition {
            client: self.client,
            deadline: self.deadline,
            state: Unlocked,
        };
        timeout_at(self.deadline.into(), waiting.wait_connected(&mut daemon))
            .await
            .map_err(|_| Error::DaemonEndpointReadyTimeout {
                endpoint: instance.endpoint(),
                launch: daemon.launch().clone(),
            })??;
        waiting.open().await
    }
}

impl Acquisition<'_, Unlocked> {
    async fn wait_connected(&self, daemon: &mut DaemonHandle) -> Result<()> {
        loop {
            if self.client.probe_state().await? == State::Running {
                return Ok(());
            }
            if let Some(status) = daemon.try_wait()? {
                // A competing server may have claimed the instance before this child.
                #[cfg(unix)]
                if DaemonClaimLock::is_held(self.client.instance())? {
                    self.retry().await;
                    continue;
                }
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

            sleep(ENDPOINT_WAIT_INTERVAL).await;
        }
    }
}

impl<S> Acquisition<'_, S> {
    fn timeout(&self) -> Error {
        Error::EndpointReadyTimeout {
            endpoint: self.client.instance().endpoint(),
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

    async fn open(&self) -> Result<Session> {
        self.check_deadline()?;
        timeout_at(self.deadline.into(), self.client.open_session())
            .await
            .map_err(|_| self.timeout())?
    }
}

pub(super) fn session_endpoint_missing(error: &client::SyndApiError) -> bool {
    matches!(
        error,
        client::SyndApiError::HttpStatus {
            status,
            url: Some(url),
        } if status.as_u16() == 404 && url.path() == "/session/open"
    )
}

pub(super) fn daemon_stop_suggestion(instance: &Instance) -> String {
    format!(
        "run `synd --sqlite-db {} --runtime-root {} daemon shutdown` and retry",
        shell_quote(instance.database()),
        shell_quote(instance.root())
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

    use crate::{Database, Instance, connection::EndpointConnectionStatus, server};

    use super::{Acquisition, Client, Error};

    mod daemon_stop_suggestion {
        use super::*;

        #[test]
        fn uses_database_and_runtime_root() {
            let instance = instance();
            let expected_db = instance.database().display();
            let root = instance.root().display();

            assert_eq!(
                super::super::daemon_stop_suggestion(&instance),
                format!(
                    "run `synd --sqlite-db {expected_db} --runtime-root {root} daemon shutdown` and retry"
                )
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
            let instance = client.instance();
            let server = spawn_old_daemon(instance.endpoint());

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
            let instance = client.instance();
            let server = spawn_old_daemon(instance.endpoint());
            locked.stop(None).await.unwrap();
            let stopped = crate::connection::EndpointConnector::new(&instance.endpoint())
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

    fn instance() -> Instance {
        let tmp = tempfile::tempdir().unwrap();
        Instance::resolve(
            &Database::sqlite(tmp.path().join("synd.db")),
            tmp.path().join("runtime"),
        )
        .unwrap()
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
