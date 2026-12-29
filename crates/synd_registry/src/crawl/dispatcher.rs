use std::sync::Arc;

use chrono::{DateTime, Utc};
use synd_support::time::Clock;
use tracing::{debug, warn};

use crate::{
    RegistryDbResult,
    config::CrawlDispatchConfig,
    crawl::{
        inflight::InflightCrawls,
        job::CrawlJob,
        queue::{DispatchEntry, DispatchQueueWriter},
        scheduler::{CrawlScheduler, ScheduleContext, ScheduleStatus},
    },
    event::{
        CrawlJobQueuedEvent, EventInterests, Reaction, Reconciler, RecordedEvents, WakeRequest,
        WorkerId, WorkerResult,
    },
    sqlite::db2,
};

/// Drives scheduling from the event loop and submits jobs to the worker queue.
pub(crate) struct CrawlDispatcher {
    db: db2::Db,
    clock: Arc<dyn Clock>,
    scheduler: CrawlScheduler,
    queue: DispatchQueueWriter,
    inflight: InflightCrawls,
    config: CrawlDispatchConfig,
}

impl CrawlDispatcher {
    pub(crate) fn new(
        db: db2::Db,
        clock: Arc<dyn Clock>,
        queue: DispatchQueueWriter,
        inflight: InflightCrawls,
        config: CrawlDispatchConfig,
    ) -> Self {
        Self {
            scheduler: CrawlScheduler::new(db.clone()),
            db,
            clock,
            queue,
            inflight,
            config,
        }
    }

    async fn dispatch(&self, jobs: Vec<CrawlJob>) -> RecordedEvents {
        if jobs.is_empty() {
            return RecordedEvents::empty();
        }
        // Reserve the SQLite writer before workers can record completion for these jobs.
        self.db
            .with_write_tx(async |tx| -> RegistryDbResult<_> {
                let queued = self.enqueue(jobs);
                let mut recorded = RecordedEvents::with_capacity(queued.len());
                for (event, queued_at) in queued {
                    recorded.extend(tx.record_event(event, queued_at).await?);
                }
                Ok(recorded)
            })
            .await
            .unwrap_or_else(|err| {
                // Rolling back the journal cannot undo a successful queue push.
                warn!(error = %err, "crawl dispatch transaction failed");
                RecordedEvents::empty()
            })
    }

    fn enqueue(&self, jobs: Vec<CrawlJob>) -> Vec<(CrawlJobQueuedEvent, DateTime<Utc>)> {
        let mut queued = Vec::with_capacity(jobs.len());
        for job in jobs {
            let Some(inflight) = self.inflight.try_claim(&job.feed_url, &job.job_id) else {
                continue;
            };
            let event = CrawlJobQueuedEvent::from(&job);
            let entry = DispatchEntry { job, inflight };
            let queued_at = self.clock.now();
            if let Err(err) = self.queue.push(entry) {
                // The entry drop released the inflight claim; the feed stays
                // due and the next pass re-dispatches it.
                warn!(error = ?err, "crawl dispatch queue push failed");
                continue;
            }
            queued.push((event, queued_at));
        }
        queued
    }

    fn wake_after(
        config: CrawlDispatchConfig,
        status: ScheduleStatus,
        now: DateTime<Utc>,
    ) -> WakeRequest {
        match status {
            ScheduleStatus::Pending => chrono::Duration::from_std(config.saturated_retry_delay)
                .map_or(WakeRequest::None, |delay| WakeRequest::at(now + delay)),
            ScheduleStatus::WaitUntil(at) => WakeRequest::at(at),
            ScheduleStatus::Idle => WakeRequest::None,
        }
    }
}

impl Reconciler for CrawlDispatcher {
    fn id(&self) -> WorkerId {
        WorkerId::CrawlDispatcher
    }

    fn wake_hints(&self) -> EventInterests {
        CrawlScheduler::interests()
    }

    async fn reconcile(&mut self, now: DateTime<Utc>) -> WorkerResult<Reaction> {
        let context = ScheduleContext {
            now,
            capacity: self.queue.remaining_capacity(),
            inflight: &self.inflight,
        };
        let (jobs, status) = self.scheduler.schedule(context).await?;
        debug!(job_count = jobs.len(), ?status, "crawl jobs scheduled");
        let recorded = self.dispatch(jobs).await;
        let wake = Self::wake_after(self.config, status, now);
        Ok(Reaction::new(recorded, wake))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn pending_jobs_use_the_dispatch_retry_delay() {
        let config = CrawlDispatchConfig {
            saturated_retry_delay: Duration::from_secs(3),
        };
        let now = DateTime::UNIX_EPOCH;
        assert_eq!(
            CrawlDispatcher::wake_after(config, ScheduleStatus::Pending, now),
            WakeRequest::at(now + chrono::Duration::seconds(3))
        );
    }
}
