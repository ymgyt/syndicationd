use std::fmt;

use tokio::sync::broadcast;
use tracing::debug;

use crate::{
    api::ApiEvent,
    journal::{Processor, ProcessorId, Sink},
};

/// Broadcasts committed API events to all listeners.
#[derive(Clone)]
pub struct ApiEventPublisher {
    sender: broadcast::Sender<ApiEvent>,
}

impl ApiEventPublisher {
    pub fn new(capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(capacity);
        Self { sender }
    }

    pub fn subscribe(&self) -> ApiEventSubscriber {
        ApiEventSubscriber {
            receiver: self.sender.subscribe(),
        }
    }

    pub fn publish(&self, event: ApiEvent) -> usize {
        self.sender.send(event).unwrap_or_default()
    }
}

impl fmt::Debug for ApiEventPublisher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiEventPublisher").finish_non_exhaustive()
    }
}

impl Default for ApiEventPublisher {
    fn default() -> Self {
        Self::new(1024)
    }
}

impl Processor for ApiEventPublisher {
    type Input = ApiEvent;

    fn id(&self) -> ProcessorId {
        ProcessorId::ApiEventPublisher
    }
}

impl Sink for ApiEventPublisher {
    async fn sink(&mut self, input: Self::Input) {
        let receivers = self.publish(input);
        debug!(receivers, "registry api event publisher delivered event");
    }
}

/// Receives API events from the registry.
pub struct ApiEventSubscriber {
    receiver: broadcast::Receiver<ApiEvent>,
}

impl ApiEventSubscriber {
    pub async fn recv(&mut self) -> Result<ApiEvent, ApiEventRecvError> {
        self.receiver.recv().await.map_err(|err| match err {
            broadcast::error::RecvError::Closed => ApiEventRecvError::Closed,
            broadcast::error::RecvError::Lagged(skipped) => ApiEventRecvError::Lagged(skipped),
        })
    }
}

/// Error returned while receiving API events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiEventRecvError {
    Closed,
    Lagged(u64),
}
