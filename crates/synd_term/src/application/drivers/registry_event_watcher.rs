use std::{
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use client::Retryability;
use futures_util::Stream;
use tokio::{sync::mpsc, task::JoinHandle};

use crate::{application::FeedApiRef, event::FeedsEvent};

use tracing::{debug, warn};

const REGISTRY_EVENT_RECONNECT_DELAY: Duration = Duration::from_secs(2);
const REGISTRY_EVENT_BUFFER_CAPACITY: usize = 1;

/// Long-lived registry event watcher and its event receiver.
pub(in crate::application) enum RegistryEventWatcher {
    Stopped,
    Watching {
        rx: mpsc::Receiver<FeedsEvent>,
        task: JoinHandle<()>,
    },
}

impl RegistryEventWatcher {
    pub(super) fn new() -> Self {
        Self::Stopped
    }

    pub(super) fn start(&mut self, feed_api: FeedApiRef) {
        if let Self::Watching { task, .. } = self
            && !task.is_finished()
        {
            return;
        }

        let (tx, rx) = mpsc::channel(REGISTRY_EVENT_BUFFER_CAPACITY);
        let task = tokio::spawn(RegistryEventWatchTask::new(feed_api, tx).run());

        *self = Self::Watching { rx, task };
    }

    pub(super) fn stop(&mut self) {
        if let Self::Watching { task, .. } = self {
            task.abort();
        }
        *self = Self::Stopped;
    }
}

/// Runs registry event watches and applies the terminal's reconnect policy.
struct RegistryEventWatchTask {
    feed_api: FeedApiRef,
    events: mpsc::Sender<FeedsEvent>,
}

impl RegistryEventWatchTask {
    fn new(feed_api: FeedApiRef, events: mpsc::Sender<FeedsEvent>) -> Self {
        Self { feed_api, events }
    }

    async fn run(self) {
        loop {
            match self.watch_once().await {
                Ok(()) => {
                    debug!("registry event watcher stopped");
                    return;
                }
                Err(error) if error.retryability() == Retryability::Retryable => {
                    warn!("registry event watcher failed; reconnecting: {error}");
                    tokio::time::sleep(REGISTRY_EVENT_RECONNECT_DELAY).await;
                }
                Err(error) => {
                    warn!("registry event watcher stopped: {error}");
                    return;
                }
            }
        }
    }

    async fn watch_once(&self) -> Result<(), client::SyndApiError> {
        let mut watch = self.feed_api.watch_registry_events().await?;

        if self
            .events
            .send(FeedsEvent::RegistryWatchReady)
            .await
            .is_err()
        {
            return Ok(());
        }
        loop {
            let event = watch.next_event().await?;
            if self.events.send(FeedsEvent::Registry(event)).await.is_err() {
                return Ok(());
            }
        }
    }
}

impl Drop for RegistryEventWatcher {
    fn drop(&mut self) {
        if let Self::Watching { task, .. } = self {
            task.abort();
        }
    }
}

impl Stream for RegistryEventWatcher {
    type Item = FeedsEvent;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        match this {
            Self::Watching { rx, .. } => match rx.poll_recv(cx) {
                Poll::Ready(Some(event)) => Poll::Ready(Some(event)),
                Poll::Ready(None) => {
                    *this = Self::Stopped;
                    Poll::Pending
                }
                Poll::Pending => Poll::Pending,
            },
            Self::Stopped => Poll::Pending,
        }
    }
}
