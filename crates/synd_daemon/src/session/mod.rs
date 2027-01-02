use crate::{CapabilitySet, Result};
use protocol::session::{CloseSessionRequest, OpenSessionResponse, RenewSessionRequest, SessionId};
#[cfg(test)]
pub(crate) use renewal::SessionRenewalObserver;
use renewal::{SessionLeaseRenewal, SessionLeaseRenewalHandle, SessionRenewalSchedule};

mod renewal;

/// An open API session with automatic lease renewal.
pub struct Session {
    client: client::Client,
    available_capabilities: CapabilitySet,
    id: SessionId,
    renewal: SessionLeaseRenewalHandle,
}

impl Session {
    pub(crate) fn from_response(
        client: client::Client,
        response: &OpenSessionResponse,
        #[cfg(test)] observer: Option<SessionRenewalObserver>,
    ) -> Self {
        let session_id = response.session_id().clone();
        let renewal = SessionLeaseRenewal::new(
            client.clone(),
            session_id.clone(),
            SessionRenewalSchedule::from_lease(response.lease()),
            #[cfg(test)]
            observer,
        )
        .spawn();
        Self {
            client,
            available_capabilities: response.available_capabilities().clone(),
            id: session_id,
            renewal,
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
        self.client
            .renew_session(RenewSessionRequest::new(self.id.clone()))
            .await?;
        Ok(())
    }

    pub async fn close(self) -> Result<()> {
        self.renewal.stop().await;
        self.client
            .close_session(CloseSessionRequest::new(self.id))
            .await?;
        Ok(())
    }
}
