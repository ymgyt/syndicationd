use std::sync::Arc;

use chrono::{DateTime, Utc};
use synd_feed::feed::service::{FeedFetchOutcome, FeedHttpStatus, FetchFeed};
use synd_support::time::Clock;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info};

use crate::{
    crawl::{
        completion::{CrawlCompletion, CrawlCompletionSummary},
        job::{CrawlJob, CrawlJobQueueLane},
        queue::{DispatchEntry, DispatchQueueReader},
        state::{CrawlHealth, CrawlState},
    },
    event::{
        CrawlJobFinishedEvent, EventWakePublisher, RecordedEvents, WorkerHandle, WorkerId,
        WorkerResult,
    },
    sqlite::db2,
};

/// Runtime configuration for the crawl job worker pool.
#[derive(Debug, Clone, Copy)]
pub struct CrawlWorkerPoolConfig {
    pub max_running_jobs: usize,
    pub manual_queue: CrawlWorkerQueueConfig,
    pub default_queue: CrawlWorkerQueueConfig,
    pub retry_queue: CrawlWorkerQueueConfig,
    pub fetch: CrawlWorkerFetchConfig,
}

impl Default for CrawlWorkerPoolConfig {
    fn default() -> Self {
        Self {
            max_running_jobs: 4,
            manual_queue: CrawlWorkerQueueConfig {
                max_running_jobs: 2,
            },
            default_queue: CrawlWorkerQueueConfig {
                max_running_jobs: 4,
            },
            retry_queue: CrawlWorkerQueueConfig {
                max_running_jobs: 1,
            },
            fetch: CrawlWorkerFetchConfig::default(),
        }
    }
}

/// Queue-local crawl worker pool configuration.
#[derive(Debug, Clone, Copy)]
pub struct CrawlWorkerQueueConfig {
    pub max_running_jobs: usize,
}

/// HTTP fetch configuration used by crawl workers.
#[derive(Debug, Clone, Copy)]
pub struct CrawlWorkerFetchConfig {
    pub user_agent: &'static str,
    pub max_body_bytes: usize,
}

impl Default for CrawlWorkerFetchConfig {
    fn default() -> Self {
        Self {
            user_agent: "syndicationd",
            max_body_bytes: 10 * 1024 * 1024,
        }
    }
}

/// Runs crawl dispatch entries handed over through the dispatch queue.
///
/// The pool is queue-driven: it awaits the next dispatched entry, waits for
/// global and lane capacity, then runs the crawl on its own task. The
/// dispatch queue is its only input; it does not consume registry events.
pub(crate) struct CrawlWorkerPool<F> {
    worker: CrawlWorker<F>,
    dispatch_queue: DispatchQueueReader,
    ct: CancellationToken,
    capacity: CrawlWorkerCapacity,
}

impl<F> CrawlWorkerPool<F> {
    pub(crate) fn new(
        worker: CrawlWorker<F>,
        dispatch_queue: DispatchQueueReader,
        config: CrawlWorkerPoolConfig,
        ct: CancellationToken,
    ) -> Self {
        Self {
            worker,
            dispatch_queue,
            ct,
            capacity: CrawlWorkerCapacity::new(config),
        }
    }
}

impl<F> CrawlWorkerPool<F>
where
    F: FetchFeed + Clone + Send + Sync + 'static,
{
    pub(crate) fn spawn(self) -> WorkerHandle {
        WorkerHandle::new(WorkerId::CrawlWorkerPool, tokio::spawn(self.run()))
    }

    async fn run(mut self) {
        debug!(
            worker = WorkerId::CrawlWorkerPool.as_str(),
            "crawl worker pool started"
        );

        loop {
            let entry = tokio::select! {
                () = self.ct.cancelled() => break,
                entry = self.dispatch_queue.recv() => match entry {
                    Some(entry) => entry,
                    None => break,
                },
            };
            let lane = entry.job.trigger.queue_lane();
            let slot = tokio::select! {
                () = self.ct.cancelled() => break,
                slot = self.capacity.reserve(lane) => slot,
            };
            self.start_worker(entry, slot);
        }

        debug!(
            worker = WorkerId::CrawlWorkerPool.as_str(),
            "crawl worker pool stopped"
        );
    }

    fn start_worker(&self, entry: DispatchEntry, slot: CrawlWorkerSlot) {
        let worker = self.worker.clone();
        let worker_ct = self.ct.child_token();
        let DispatchEntry { job, inflight } = entry;
        tokio::spawn(async move {
            info!(
                worker = WorkerId::CrawlWorkerPool.as_str(),
                job_id = %job.job_id,
                feed_url = job.feed_url.as_str(),
                queue = slot.lane().as_str(),
                trigger = job.trigger.as_str(),
                "crawl job started"
            );

            let lane = slot.lane();
            if let Err(err) = worker.run(job, lane, worker_ct).await {
                error!(
                    worker = WorkerId::CrawlWorkerPool.as_str(),
                    queue = lane.as_str(),
                    error = %err,
                    "crawl worker failed job"
                );
            }
            // The inflight claim releases only after the completion commit,
            // so the dispatcher never double-dispatches a running feed.
            drop(inflight);
            drop(slot);
        });
    }
}

/// Runs one dispatched crawl through fetch, classification, and completion
/// recording.
#[derive(Clone)]
pub(crate) struct CrawlWorker<F> {
    db: db2::Db,
    fetcher: F,
    wake_publisher: EventWakePublisher,
    clock: Arc<dyn Clock>,
}

impl<F> CrawlWorker<F> {
    pub(crate) fn new(
        db: db2::Db,
        fetcher: F,
        wake_publisher: EventWakePublisher,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            db,
            fetcher,
            wake_publisher,
            clock,
        }
    }
}

impl<F> CrawlWorker<F>
where
    F: FetchFeed + Send + Sync,
{
    #[tracing::instrument(
        name = "registry.crawl.worker.run",
        skip_all,
        fields(
            worker = WorkerId::CrawlWorkerPool.as_str(),
            job_id = %job.job_id,
            queue = lane.as_str()
        )
    )]
    async fn run(
        self,
        job: CrawlJob,
        lane: CrawlJobQueueLane,
        ct: CancellationToken,
    ) -> WorkerResult<()> {
        let job_id = job.job_id.clone();
        let feed_url = job.feed_url.clone();
        let trigger = job.trigger;
        let started_at = self.clock.now();
        let previous_state = self.db.find_crawl_state(&feed_url).await?;
        let request = job.fetch_request(previous_state.as_ref());

        let outcome = tokio::select! {
            () = ct.cancelled() => {
                debug!(
                    worker = WorkerId::CrawlWorkerPool.as_str(),
                    job_id = %job.job_id,
                    queue = lane.as_str(),
                    "crawl worker cancelled before fetch completed"
                );
                return Ok(());
            }
            outcome = self.fetcher.fetch_feed(request) => outcome,
        };

        let finished_at = self.clock.now();
        let (summary, recorded) = self
            .record_completion(job, outcome, previous_state, started_at, finished_at)
            .await?;
        info!(
            job_id = %job_id,
            feed_url = feed_url.as_str(),
            queue = lane.as_str(),
            trigger = trigger.as_str(),
            outcome = summary.outcome.as_str(),
            http_status = summary.http_status.map(FeedHttpStatus::as_u16),
            error_kind = summary.error_kind,
            duration_ms = (finished_at - started_at).num_milliseconds(),
            "crawl job completed"
        );
        self.wake_publisher.publish(recorded);
        Ok(())
    }

    /// Records what the finished crawl leaves behind in one transaction:
    /// the body blob, the crawl-state summary, the served requests,
    /// and the `CrawlJobFinished` fact.
    async fn record_completion(
        &self,
        job: CrawlJob,
        outcome: FeedFetchOutcome,
        previous_state: Option<CrawlState>,
        started_at: DateTime<Utc>,
        finished_at: DateTime<Utc>,
    ) -> WorkerResult<(CrawlCompletionSummary, RecordedEvents)> {
        let previous_conditional = previous_state
            .as_ref()
            .map_or_default(|state| state.conditional.clone());
        let completion =
            CrawlCompletion::classify(outcome, started_at, finished_at, &previous_conditional);
        let health = CrawlHealth::for_last_result(&completion.last, previous_state.as_ref());

        let state = CrawlState {
            feed_url: job.feed_url.clone(),
            last: completion.last,
            health,
            conditional: completion.conditional,
        };
        let recorded_events = self
            .db
            .with_write_tx(async |tx| {
                let body_blob = match completion.body {
                    Some(bytes) => Some(tx.put_blob(&bytes, finished_at).await?),
                    None => None,
                };
                tx.save_crawl_state(state).await?;
                tx.delete_crawl_requests(&job.request_ids).await?;
                let event =
                    CrawlJobFinishedEvent::new(job.job_id, job.feed_url, started_at, body_blob);
                tx.record_event(event, self.clock.now()).await
            })
            .await?;
        Ok((completion.summary, recorded_events))
    }
}

/// Runtime permits controlling global and lane-local crawl concurrency.
struct CrawlWorkerCapacity {
    global: Arc<Semaphore>,
    manual: Arc<Semaphore>,
    default: Arc<Semaphore>,
    retry: Arc<Semaphore>,
}

impl CrawlWorkerCapacity {
    fn new(config: CrawlWorkerPoolConfig) -> Self {
        Self {
            global: Arc::new(Semaphore::new(config.max_running_jobs)),
            manual: Arc::new(Semaphore::new(config.manual_queue.max_running_jobs)),
            default: Arc::new(Semaphore::new(config.default_queue.max_running_jobs)),
            retry: Arc::new(Semaphore::new(config.retry_queue.max_running_jobs)),
        }
    }

    /// Waits until both a global and a lane slot are available.
    ///
    /// The global permit is held while waiting for the lane permit, so a
    /// saturated lane blocks subsequent dispatches (head-of-line), matching
    /// the single-consumer dispatch queue semantics.
    async fn reserve(&self, lane: CrawlJobQueueLane) -> CrawlWorkerSlot {
        let global_permit = Arc::clone(&self.global)
            .acquire_owned()
            .await
            .expect("crawl worker global semaphore is never closed");
        let lane_permit = self
            .lane_capacity(lane)
            .acquire_owned()
            .await
            .expect("crawl worker lane semaphore is never closed");

        CrawlWorkerSlot {
            lane,
            _global_permit: global_permit,
            _lane_permit: lane_permit,
        }
    }

    #[cfg(test)]
    fn try_reserve(&self, lane: CrawlJobQueueLane) -> Option<CrawlWorkerSlot> {
        let lane_capacity = self.lane_capacity(lane);
        if self.global.available_permits() == 0 || lane_capacity.available_permits() == 0 {
            return None;
        }

        let global_permit = Arc::clone(&self.global).try_acquire_owned().ok()?;
        let lane_permit = lane_capacity.try_acquire_owned().ok()?;

        Some(CrawlWorkerSlot {
            lane,
            _global_permit: global_permit,
            _lane_permit: lane_permit,
        })
    }

    fn lane_capacity(&self, lane: CrawlJobQueueLane) -> Arc<Semaphore> {
        match lane {
            CrawlJobQueueLane::Default => Arc::clone(&self.default),
            CrawlJobQueueLane::Manual => Arc::clone(&self.manual),
            CrawlJobQueueLane::Retry => Arc::clone(&self.retry),
        }
    }
}

/// Acquired capacity permits for one running crawl job.
struct CrawlWorkerSlot {
    lane: CrawlJobQueueLane,
    _global_permit: OwnedSemaphorePermit,
    _lane_permit: OwnedSemaphorePermit,
}

impl CrawlWorkerSlot {
    fn lane(&self) -> CrawlJobQueueLane {
        self.lane
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CrawlWorkerCapacity, CrawlWorkerFetchConfig, CrawlWorkerPoolConfig, CrawlWorkerQueueConfig,
    };
    use crate::crawl::job::CrawlJobQueueLane;

    mod requests {
        use chrono::Utc;
        use std::{path::Path, sync::Arc};
        use synd_feed::{
            feed::service::{
                FeedFetchFailure, FeedFetchFailureKind, FeedFetchOutcome, FeedService,
            },
            types::{FeedUrl, SubscriptionLabels},
        };
        use synd_support::time::SystemClock;

        use crate::{
            RequestCrawlCommand, SubscriberId, Subscription,
            crawl::{
                inflight::InflightCrawls,
                job::CrawlJobTrigger,
                policy::CrawlPolicy,
                request::CrawlRequestHandler,
                scheduler::{CrawlScheduler, ScheduleContext},
                target_list::CrawlTargetState,
                worker::CrawlWorker,
            },
            event::EventWakePublisher,
            handler::CommandHandler,
            sqlite::SqliteFeedRegistryDb,
        };

        #[tokio::test]
        async fn one_job_serves_only_the_requests_selected_for_it() -> anyhow::Result<()> {
            let db = SqliteFeedRegistryDb::migrate_and_open(Path::new(":memory:")).await?;
            let url = FeedUrl::parse("https://example.org/feed")?;
            let subscription = Subscription {
                subscriber_id: SubscriberId::new("alice"),
                feed_url: url.clone(),
                labels: SubscriptionLabels::default(),
                crawl_policy: CrawlPolicy::manual(),
                subscribed_at: Utc::now(),
            };
            db.db2
                .with_write_tx(async |tx| {
                    tx.insert_subscription(&subscription).await?;
                    tx.save_crawl_target_state(
                        &url,
                        &CrawlTargetState::Active {
                            effective_policy: subscription.crawl_policy,
                        },
                    )
                    .await
                })
                .await?;
            let handler = CrawlRequestHandler::new(db.db2.clone(), Arc::new(SystemClock));
            let command = RequestCrawlCommand { feed_url: url };
            let first = handler.handle(command.clone()).await?.output.request_id;
            let second = handler.handle(command.clone()).await?.output.request_id;
            assert_ne!(first, second);

            let scheduler = CrawlScheduler::new(db.db2.clone());
            let (mut jobs, _) = scheduler
                .schedule(ScheduleContext {
                    now: Utc::now(),
                    capacity: 1,
                    inflight: &InflightCrawls::new(),
                })
                .await?;
            assert_eq!(jobs.len(), 1);
            assert_eq!(jobs[0].trigger, CrawlJobTrigger::Requested);
            assert_eq!(jobs[0].request_ids.len(), 2);
            assert!(jobs[0].request_ids.contains(&first));
            assert!(jobs[0].request_ids.contains(&second));

            let third = handler.handle(command).await?.output.request_id;
            let worker = CrawlWorker::new(
                db.db2.clone(),
                FeedService::new("test", 1024),
                EventWakePublisher::new(8),
                Arc::new(SystemClock),
            );
            let outcome = FeedFetchOutcome::FetchFailed(FeedFetchFailure {
                kind: FeedFetchFailureKind::Timeout,
                message: "timeout".to_owned(),
            });
            let now = Utc::now();
            worker
                .record_completion(jobs.remove(0), outcome, None, now, now)
                .await?;
            let pending = db
                .db2
                .with_read_tx(async |tx| tx.pending_crawl_requests().await)
                .await?;
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].id, third);
            Ok(())
        }
    }

    mod capacity {
        use super::{CrawlJobQueueLane, CrawlWorkerCapacity, config};

        #[test]
        fn enforces_global_and_lane_capacity() {
            let capacity = CrawlWorkerCapacity::new(config(2, 1, 2, 1));

            let manual = capacity
                .try_reserve(CrawlJobQueueLane::Manual)
                .expect("manual slot should be available");
            assert!(capacity.try_reserve(CrawlJobQueueLane::Manual).is_none());

            let default = capacity
                .try_reserve(CrawlJobQueueLane::Default)
                .expect("default slot should be available");
            assert!(capacity.try_reserve(CrawlJobQueueLane::Retry).is_none());

            drop(manual);
            let retry = capacity
                .try_reserve(CrawlJobQueueLane::Retry)
                .expect("released global slot should be reusable");

            drop(default);
            drop(retry);
        }
    }

    fn config(
        max_running_jobs: usize,
        manual_max_running_jobs: usize,
        default_max_running_jobs: usize,
        retry_max_running_jobs: usize,
    ) -> CrawlWorkerPoolConfig {
        CrawlWorkerPoolConfig {
            max_running_jobs,
            manual_queue: CrawlWorkerQueueConfig {
                max_running_jobs: manual_max_running_jobs,
            },
            default_queue: CrawlWorkerQueueConfig {
                max_running_jobs: default_max_running_jobs,
            },
            retry_queue: CrawlWorkerQueueConfig {
                max_running_jobs: retry_max_running_jobs,
            },
            fetch: CrawlWorkerFetchConfig::default(),
        }
    }
}
