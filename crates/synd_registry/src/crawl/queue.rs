use tokio::sync::mpsc;

use crate::crawl::{inflight::InflightGuard, job::CrawlJob};

/// Worker-facing crawl request whose dispatch order has already been decided.
///
/// Carries the inflight claim: dropping the entry (or finishing the crawl)
/// releases the claim.
#[derive(Debug)]
pub(crate) struct DispatchEntry {
    pub(crate) job: CrawlJob,
    pub(crate) inflight: InflightGuard,
}

pub(crate) fn dispatch_queue(capacity: usize) -> (DispatchQueueWriter, DispatchQueueReader) {
    let (sender, receiver) = mpsc::channel(capacity);
    (
        DispatchQueueWriter { sender },
        DispatchQueueReader { receiver },
    )
}

/// Sender side of the worker-facing dispatch queue.
#[derive(Debug, Clone)]
pub(crate) struct DispatchQueueWriter {
    sender: mpsc::Sender<DispatchEntry>,
}

impl DispatchQueueWriter {
    pub(crate) fn remaining_capacity(&self) -> usize {
        self.sender.capacity()
    }

    pub(crate) fn push(&self, entry: DispatchEntry) -> Result<(), DispatchQueuePushError> {
        self.sender.try_send(entry).map_err(|err| match err {
            mpsc::error::TrySendError::Full(_) => DispatchQueuePushError::Full,
            mpsc::error::TrySendError::Closed(_) => DispatchQueuePushError::Closed,
        })
    }
}

/// Receiver side of the worker-facing dispatch queue.
#[derive(Debug)]
pub(crate) struct DispatchQueueReader {
    receiver: mpsc::Receiver<DispatchEntry>,
}

impl DispatchQueueReader {
    /// Waits for the next dispatched entry; `None` when all writers dropped.
    pub(crate) async fn recv(&mut self) -> Option<DispatchEntry> {
        self.receiver.recv().await
    }
}

#[derive(Debug)]
pub(crate) enum DispatchQueuePushError {
    Full,
    Closed,
}
