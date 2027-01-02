use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus},
};

use api::session::DaemonSessionConfig;
use stdx::time::humantime::HumanDuration;
use tracing::{debug, warn};

use crate::{Client, Result, startup::StartupLock};

const RUNTIME_ROOT_ENV: &str = "SYND_RUNTIME_ROOT";

/// Information about a daemon process launch attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchInfo {
    executable: PathBuf,
    arguments: Vec<OsString>,
    environment: Vec<(OsString, OsString)>,
    log: PathBuf,
}

#[bon::bon]
impl LaunchInfo {
    #[builder(start_fn = daemon_serve, finish_fn = build)]
    fn new(
        executable: PathBuf,
        database: &Path,
        root: &Path,
        log: PathBuf,
        session: DaemonSessionConfig,
    ) -> Self {
        let lease = HumanDuration::from(session.lease_policy().lease_duration());
        let grace = HumanDuration::from(session.idle_shutdown_grace());
        let mut arguments = vec![
            "daemon".into(),
            "serve".into(),
            "--auto-started".into(),
            "--sqlite-db".into(),
            database.into(),
            "--session-lease-duration".into(),
            String::from(lease).into(),
            "--session-idle-shutdown-grace".into(),
            String::from(grace).into(),
        ];
        if let Some(grace) = session.initial_idle_shutdown_grace() {
            arguments.push("--initial-idle-shutdown-grace".into());
            arguments.push(String::from(HumanDuration::from(grace)).into());
        }
        Self {
            executable,
            arguments,
            environment: vec![(RUNTIME_ROOT_ENV.into(), root.into())],
            log,
        }
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    pub fn arguments(&self) -> &[OsString] {
        &self.arguments
    }

    pub fn environment(&self) -> &[(OsString, OsString)] {
        &self.environment
    }

    pub fn log(&self) -> &Path {
        &self.log
    }
}

/// Handle for a daemon process spawned by session acquisition.
pub(crate) struct DaemonHandle {
    child: Option<Child>,
    launch: LaunchInfo,
}

impl DaemonHandle {
    pub(super) fn spawn(client: &Client, startup: StartupLock) -> Result<Self> {
        let instance = client.instance();
        let launch = LaunchInfo::daemon_serve()
            .executable(
                client
                    .executable
                    .clone()
                    .ok_or(crate::Error::DaemonExecutableRequired)?,
            )
            .database(instance.database())
            .root(instance.root())
            .log(client.log_file.clone())
            .session(client.session)
            .build();
        let log = Self::open_log(launch.log())?;
        debug!(daemon_launch = ?launch, "Launching daemon");
        let child = Command::new(launch.executable())
            .args(launch.arguments())
            .envs(
                launch
                    .environment()
                    .iter()
                    .map(|(name, value)| (name, value)),
            )
            .stdin(startup.into_stdio())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()?;
        Ok(Self {
            child: Some(child),
            launch,
        })
    }

    fn open_log(path: &Path) -> Result<File> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(OpenOptions::new().append(true).create(true).open(path)?)
    }

    pub(crate) fn launch(&self) -> &LaunchInfo {
        &self.launch
    }

    pub(crate) fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        self.child
            .as_mut()
            .expect("child is owned until drop")
            .try_wait()
            .map_err(Into::into)
    }
}

impl Drop for DaemonHandle {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        // Session acquisition can time out or be cancelled while the daemon is starting.
        if let Err(error) = std::thread::Builder::new().spawn(move || match child.wait() {
            Ok(status) => {
                debug!(%status, "Daemon process exited");
            }
            Err(error) => {
                warn!(%error, "Failed to wait for daemon process");
            }
        }) {
            warn!(%error, "Failed to spawn daemon waiter");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, path::Path, time::Duration};

    use api::session::{DaemonSessionConfig, DaemonSessionLeasePolicy};

    use super::{DaemonHandle, LaunchInfo};

    mod daemon_serve_command {
        use super::*;

        #[test]
        fn uses_database_path() {
            let command = LaunchInfo::daemon_serve()
                .executable("/usr/bin/synd".into())
                .database(Path::new("/tmp/synd.db"))
                .root(Path::new("/tmp/synd-daemon"))
                .log("/tmp/daemon.log".into())
                .session(DaemonSessionConfig::default())
                .build();

            assert_eq!(command.executable, Path::new("/usr/bin/synd"));
            assert_eq!(
                command.arguments.as_slice(),
                [
                    OsString::from("daemon"),
                    OsString::from("serve"),
                    OsString::from("--auto-started"),
                    OsString::from("--sqlite-db"),
                    OsString::from("/tmp/synd.db"),
                    OsString::from("--session-lease-duration"),
                    OsString::from("3m"),
                    OsString::from("--session-idle-shutdown-grace"),
                    OsString::from("30s"),
                ]
            );
        }

        #[test]
        fn includes_session_config() {
            let command = LaunchInfo::daemon_serve()
                .executable("/usr/bin/synd".into())
                .database(Path::new("/tmp/synd.db"))
                .root(Path::new("/tmp/synd-daemon"))
                .log("/tmp/daemon.log".into())
                .session(DaemonSessionConfig::new(
                    DaemonSessionLeasePolicy::new(Duration::from_mins(1), Duration::from_secs(5)),
                    Duration::from_mins(2),
                ))
                .build();

            assert_eq!(
                command.arguments.as_slice(),
                [
                    OsString::from("daemon"),
                    OsString::from("serve"),
                    OsString::from("--auto-started"),
                    OsString::from("--sqlite-db"),
                    OsString::from("/tmp/synd.db"),
                    OsString::from("--session-lease-duration"),
                    OsString::from("1m"),
                    OsString::from("--session-idle-shutdown-grace"),
                    OsString::from("2m"),
                ]
            );
        }
    }

    mod launch_log {
        use super::*;

        #[test]
        fn creates_parent_dir() {
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("nested").join("daemon.log");

            let _opened = DaemonHandle::open_log(&log).unwrap();

            assert!(log.exists());
        }
    }

    mod launch_environment {
        use super::*;

        #[test]
        fn includes_runtime_root() {
            let command = LaunchInfo::daemon_serve()
                .executable("/usr/bin/synd".into())
                .database(Path::new("/tmp/synd.db"))
                .root(Path::new("/tmp/synd-daemon"))
                .log("/tmp/daemon.log".into())
                .session(DaemonSessionConfig::default())
                .build();

            assert_eq!(
                command.environment(),
                [(
                    OsString::from(super::super::RUNTIME_ROOT_ENV),
                    OsString::from("/tmp/synd-daemon"),
                )]
            );
        }
    }
}
