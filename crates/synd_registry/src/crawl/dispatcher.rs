use chrono::{DateTime, Utc};
use tracing::{debug, warn};

use crate::{
    config::CrawlDispatchConfig,
    crawl::{
        inflight::InflightCrawls,
        job::CrawlJob,
        queue::{DispatchEntry, DispatchQueueWriter},
        scheduler::{CrawlScheduler, ScheduleContext, ScheduleStatus},
    },
    event::{
        EventInterests, Reaction, Reconciler, RecordedEvents, WakeRequest, WorkerId, WorkerResult,
    },
};

/// Drives scheduling from the event loop and submits jobs to the worker queue.
pub(crate) struct CrawlDispatcher {
    scheduler: CrawlScheduler,
    queue: DispatchQueueWriter,
    inflight: InflightCrawls,
    config: CrawlDispatchConfig,
}

impl CrawlDispatcher {
    pub(crate) fn new(
        scheduler: CrawlScheduler,
        queue: DispatchQueueWriter,
        inflight: InflightCrawls,
        config: CrawlDispatchConfig,
    ) -> Self {
        Self {
            scheduler,
            queue,
            inflight,
            config,
        }
    }

    fn dispatch(&self, jobs: Vec<CrawlJob>) {
        for job in jobs {
            let Some(inflight) = self.inflight.try_claim(&job.feed_url, &job.job_id) else {
                continue;
            };
            let entry = DispatchEntry { job, inflight };
            if let Err(err) = self.queue.push(entry) {
                // The entry drop released the inflight claim; the feed stays
                // due and the next pass re-dispatches it.
                warn!(error = ?err, "crawl dispatch queue push failed");
            }
        }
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
        self.dispatch(jobs);
        let wake = Self::wake_after(self.config, status, now);
        Ok(Reaction::new(RecordedEvents::empty(), wake))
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
