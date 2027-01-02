use std::{io, path::PathBuf, time::Duration};

use anyhow::Context as _;
use clap::{Args, Subcommand};
use daemon::{
    DaemonIdleShutdownStatus, DaemonSessionStatus, Database, Server, State, Status, server,
};
use serde::Serialize;
use stdx::time::humantime::{HumanDuration, parse_duration};

use crate::{
    cli::OutputFormat,
    config::{self, ConfigResolver},
};

/// Manage the daemon
#[derive(Args, Debug)]
pub struct DaemonCommand {
    #[command(subcommand)]
    command: DaemonSubcommand,
}

#[derive(Subcommand, Debug)]
enum DaemonSubcommand {
    Serve(DaemonServeCommand),
    Status(DaemonStatusCommand),
    Shutdown(DaemonShutdownCommand),
}

impl DaemonCommand {
    pub(crate) fn is_auto_started(&self) -> bool {
        matches!(&self.command, DaemonSubcommand::Serve(serve) if serve.auto_started)
    }

    pub async fn run(self, config: &ConfigResolver) -> anyhow::Result<()> {
        match self.command {
            DaemonSubcommand::Serve(serve) => serve.run(config).await,
            DaemonSubcommand::Status(status) => status.run(config).await,
            DaemonSubcommand::Shutdown(shutdown) => shutdown.run(config).await,
        }
    }
}

/// Serve one instance as a daemon
#[derive(Args, Debug)]
struct DaemonServeCommand {
    /// The launching client passed the startup lock on stdin.
    #[arg(long, hide = true)]
    auto_started: bool,
    #[arg(long, hide = true, value_parser = parse_duration)]
    initial_idle_shutdown_grace: Option<Duration>,
    /// `SQLite` database path served by this daemon
    #[arg(long = "sqlite-db")]
    sqlite_db: Option<PathBuf>,
    /// Session lease duration granted by this daemon
    #[arg(long, value_parser = parse_duration, env = config::env::DAEMON_SESSION_LEASE_DURATION)]
    session_lease_duration: Option<Duration>,
    /// Grace period before this daemon shuts down after all sessions are gone
    #[arg(long, value_parser = parse_duration, env = config::env::DAEMON_SESSION_IDLE_SHUTDOWN_GRACE)]
    session_idle_shutdown_grace: Option<Duration>,
}

impl DaemonServeCommand {
    async fn run(self, config: &ConfigResolver) -> anyhow::Result<()> {
        let sqlite_db = self.sqlite_db.unwrap_or_else(|| config.sqlite_db());
        let lease = self
            .session_lease_duration
            .unwrap_or_else(|| config.daemon_session_lease_duration());
        let grace = self
            .session_idle_shutdown_grace
            .unwrap_or_else(|| config.daemon_session_idle_shutdown_grace());
        let daemon_config = server::Config::builder()
            .database(Database::sqlite(sqlite_db))
            .runtime_root(config.daemon_runtime_root())
            .log_file(config.log_file())
            .lease_duration(lease)
            .idle_shutdown_grace(grace)
            .maybe_initial_idle_shutdown_grace(self.initial_idle_shutdown_grace)
            .build();
        let server = Server::new(daemon_config);
        if self.auto_started {
            server.serve_spawned().await?;
        } else {
            server.serve().await?;
        }
        Ok(())
    }
}

/// Show daemon status for the configured instance
#[derive(Args, Debug)]
struct DaemonStatusCommand {
    /// Output format
    #[arg(short = 'o', long = "output", value_enum, default_value_t = OutputFormat::Human)]
    output: OutputFormat,
}

impl DaemonStatusCommand {
    async fn run(self, config: &ConfigResolver) -> anyhow::Result<()> {
        let status = config
            .daemon_client()?
            .inspect()
            .await
            .context("Failed to inspect daemon")?;
        DaemonStatusOutput::from(&status).write_as(self.output, &mut io::stdout().lock())
    }
}

/// Request daemon shutdown for the configured instance
#[derive(Args, Debug)]
struct DaemonShutdownCommand {
    /// Output format
    #[arg(short = 'o', long = "output", value_enum, default_value_t = OutputFormat::Human)]
    output: OutputFormat,
}

impl DaemonShutdownCommand {
    async fn run(self, config: &ConfigResolver) -> anyhow::Result<()> {
        let result = config
            .daemon_client()?
            .shutdown()
            .await
            .context("Failed to shut down daemon")?;
        DaemonStatusOutput::from(result.status()).write_as(self.output, &mut io::stdout().lock())
    }
}

fn daemon_state_label(state: State) -> &'static str {
    match state {
        State::Running => "running",
        State::NotRunning => "not-running",
        State::Unresponsive => "unresponsive",
    }
}

#[derive(Debug, Serialize)]
struct DaemonStatusOutput {
    state: &'static str,
    pid: Option<u32>,
    #[serde(rename = "placement")]
    instance: DaemonInstanceOutput,
    sessions: Option<DaemonSessionsOutput>,
}

impl DaemonStatusOutput {
    fn write_as(&self, format: OutputFormat, writer: &mut impl io::Write) -> anyhow::Result<()> {
        match format {
            OutputFormat::Human => self.write_human(writer)?,
            OutputFormat::Json => {
                serde_json::to_writer_pretty(&mut *writer, self)?;
                writeln!(writer)?;
            }
        }

        Ok(())
    }

    fn write_human(&self, writer: &mut impl io::Write) -> io::Result<()> {
        writeln!(writer, "state: {}", self.state)?;
        if let Some(pid) = self.pid {
            writeln!(writer, "pid: {pid}")?;
        }
        writeln!(writer, "instance: {}", self.instance.runtime_instance_id)?;
        writeln!(
            writer,
            "runtime root: {}",
            self.instance.runtime_root.display()
        )?;
        writeln!(writer, "database: {}", self.instance.database.display())?;
        writeln!(writer, "endpoint: {}", self.instance.endpoint.display())?;
        writeln!(
            writer,
            "startup lock: {}",
            self.instance.startup_lock.display()
        )?;
        writeln!(
            writer,
            "daemon claim: {}",
            self.instance.daemon_claim.display()
        )?;
        writeln!(
            writer,
            "daemon claim lock: {}",
            self.instance.daemon_claim_lock.display()
        )?;

        if let Some(sessions) = &self.sessions {
            sessions.write_human(writer)?;
        }

        Ok(())
    }
}

impl From<&Status> for DaemonStatusOutput {
    fn from(status: &Status) -> Self {
        let instance = status.instance();

        Self {
            state: daemon_state_label(status.state()),
            pid: status.pid(),
            instance: DaemonInstanceOutput {
                runtime_root: instance.root().to_path_buf(),
                runtime_instance_id: instance.id().to_string(),
                database: instance.database().to_path_buf(),
                endpoint: instance.endpoint(),
                startup_lock: instance.startup_lock(),
                daemon_claim: instance.claim(),
                daemon_claim_lock: instance.claim_lock(),
            },
            sessions: status.sessions().map(DaemonSessionsOutput::from),
        }
    }
}

#[derive(Debug, Serialize)]
struct DaemonInstanceOutput {
    runtime_root: PathBuf,
    runtime_instance_id: String,
    database: PathBuf,
    endpoint: PathBuf,
    startup_lock: PathBuf,
    daemon_claim: PathBuf,
    daemon_claim_lock: PathBuf,
}

#[derive(Debug, Serialize)]
struct DaemonSessionsOutput {
    active_sessions: usize,
    lease_duration: Duration,
    sweep_interval: Duration,
    idle_shutdown: DaemonIdleShutdownOutput,
}

impl DaemonSessionsOutput {
    fn write_human(&self, writer: &mut impl io::Write) -> io::Result<()> {
        writeln!(writer, "active sessions: {}", self.active_sessions)?;
        writeln!(
            writer,
            "session lease: {}",
            HumanDuration::from(self.lease_duration)
        )?;
        writeln!(
            writer,
            "session sweep interval: {}",
            HumanDuration::from(self.sweep_interval)
        )?;
        self.idle_shutdown.write_human(writer)
    }
}

impl From<&DaemonSessionStatus> for DaemonSessionsOutput {
    fn from(status: &DaemonSessionStatus) -> Self {
        Self {
            active_sessions: status.active_sessions(),
            lease_duration: status.lease_duration(),
            sweep_interval: status.sweep_interval(),
            idle_shutdown: DaemonIdleShutdownOutput::from(status.idle_shutdown()),
        }
    }
}

#[derive(Debug, Serialize)]
struct DaemonIdleShutdownOutput {
    enabled: bool,
    grace: Option<Duration>,
    pending: bool,
}

impl DaemonIdleShutdownOutput {
    fn write_human(&self, writer: &mut impl io::Write) -> io::Result<()> {
        let state = if self.enabled { "enabled" } else { "disabled" };
        writeln!(writer, "idle shutdown: {state}")?;
        if let Some(grace) = self.grace {
            writeln!(
                writer,
                "idle shutdown grace: {}",
                HumanDuration::from(grace)
            )?;
        }
        writeln!(writer, "idle shutdown pending: {}", self.pending)
    }
}

impl From<&DaemonIdleShutdownStatus> for DaemonIdleShutdownOutput {
    fn from(status: &DaemonIdleShutdownStatus) -> Self {
        Self {
            enabled: status.is_enabled(),
            grace: status.grace(),
            pending: status.is_pending(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn writes_instance_in_human_status() {
        let output = DaemonStatusOutput {
            state: "not-running",
            pid: None,
            instance: DaemonInstanceOutput {
                runtime_root: PathBuf::from("/runtime"),
                runtime_instance_id: "runtime-1".to_owned(),
                database: PathBuf::from("/data/synd.db"),
                endpoint: PathBuf::from("/runtime/api.sock"),
                startup_lock: PathBuf::from("/runtime/api.lock"),
                daemon_claim: PathBuf::from("/runtime/daemon.json"),
                daemon_claim_lock: PathBuf::from("/runtime/daemon.lock"),
            },
            sessions: None,
        };
        let mut buffer = Vec::new();

        output.write_human(&mut buffer).unwrap();

        assert_eq!(
            String::from_utf8(buffer).unwrap(),
            "\
state: not-running
instance: runtime-1
runtime root: /runtime
database: /data/synd.db
endpoint: /runtime/api.sock
startup lock: /runtime/api.lock
daemon claim: /runtime/daemon.json
daemon claim lock: /runtime/daemon.lock
"
        );
    }
}
