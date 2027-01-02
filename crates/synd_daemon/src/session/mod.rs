use crate::{CapabilitySet, Result};
use protocol::session::{CloseSessionRequest, RenewSessionRequest, SessionId, SessionLease};
#[cfg(test)]
pub(crate) use renewal::SessionRenewalObserver;
use renewal::{SessionLeaseRenewal, SessionLeaseRenewalHandle, SessionRenewalSchedule};

mod renewal;

pub struct Session {
    client: client::Client,
    available_capabilities: CapabilitySet,
    handle: Handle,
}

impl Session {
    pub fn new(
        client: client::Client,
        available_capabilities: CapabilitySet,
        handle: Handle,
    ) -> Self {
        Self {
            client,
            available_capabilities,
            handle,
        }
    }

    pub fn client(&self) -> &client::Client {
        &self.client
    }

    pub fn available_capabilities(&self) -> &CapabilitySet {
        &self.available_capabilities
    }

    /// Confirm the daemon still recognizes this session and renew its lease.
    pub async fn renew_lease(&self) -> Result<()> {
        if let HandleKind::Daemon(handle) = &self.handle.kind {
            handle
                .client
                .renew_session(RenewSessionRequest::new(handle.session_id.clone()))
                .await?;
        }

        Ok(())
    }

    pub async fn close(self) -> Result<()> {
        self.handle.close().await
    }
}

pub struct Handle {
    kind: HandleKind,
}

enum HandleKind {
    Inert,
    Daemon(Box<DaemonSessionHandle>),
}

impl Handle {
    pub fn inert() -> Self {
        Self {
            kind: HandleKind::Inert,
        }
    }

    #[cfg(not(test))]
    pub(crate) fn daemon(
        client: client::Client,
        session_id: SessionId,
        lease: SessionLease,
    ) -> Self {
        Self {
            kind: HandleKind::Daemon(Box::new(DaemonSessionHandle::new(
                client, session_id, lease,
            ))),
        }
    }

    #[cfg(test)]
    pub(crate) fn daemon(
        client: client::Client,
        session_id: SessionId,
        lease: SessionLease,
        renewal_observer: Option<SessionRenewalObserver>,
    ) -> Self {
        Self {
            kind: HandleKind::Daemon(Box::new(DaemonSessionHandle::new(
                client,
                session_id,
                lease,
                renewal_observer,
            ))),
        }
    }

    pub async fn close(self) -> Result<()> {
        match self.kind {
            HandleKind::Inert => Ok(()),
            HandleKind::Daemon(handle) => handle.close().await,
        }
    }
}

/// Client-side handle used to close an accepted daemon session.
struct DaemonSessionHandle {
    client: client::Client,
    session_id: SessionId,
    renewal: SessionLeaseRenewalHandle,
}

impl DaemonSessionHandle {
    #[cfg(not(test))]
    fn new(client: client::Client, session_id: SessionId, lease: SessionLease) -> Self {
        let renewal = {
            let schedule = SessionRenewalSchedule::from_lease(lease);
            SessionLeaseRenewal::new(client.clone(), session_id.clone(), schedule).spawn()
        };

        Self {
            client,
            session_id,
            renewal,
        }
    }

    #[cfg(test)]
    fn new(
        client: client::Client,
        session_id: SessionId,
        lease: SessionLease,
        renewal_observer: Option<SessionRenewalObserver>,
    ) -> Self {
        let renewal = {
            let schedule = SessionRenewalSchedule::from_lease(lease);
            SessionLeaseRenewal::new(
                client.clone(),
                session_id.clone(),
                schedule,
                renewal_observer,
            )
            .spawn()
        };

        Self {
            client,
            session_id,
            renewal,
        }
    }

    async fn close(self) -> Result<()> {
        self.renewal.stop().await;
        self.client
            .close_session(CloseSessionRequest::new(self.session_id))
            .await?;

        Ok(())
    }
}
