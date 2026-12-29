use std::sync::Arc;

use synd_feed::feed::service::{FeedBodyFetchOutcome, FetchFeedBody};
use synd_support::time::Clock;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info};

use crate::{
    crawl::{
        job::CrawlJobQueueLane,
        queue::{DispatchEntry, DispatchQueueReader},
        result::{CrawlOutcome, CrawlResult},
    },
    event::{CrawlJobFinishedEvent, EventWakePublisher, WorkerHandle, WorkerId, WorkerResult},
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
    F: FetchFeedBody + Clone + 'static,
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
        tokio::spawn(async move {
            let job = &entry.job;
            info!(
                worker = WorkerId::CrawlWorkerPool.as_str(),
                job_id = %job.job_id,
                feed_url = job.feed_url.as_str(),
                queue = slot.lane().as_str(),
                trigger = job.trigger.as_str(),
                "crawl job started"
            );

            let lane = slot.lane();
            if let Err(err) = worker.run(entry, lane, worker_ct).await {
                error!(
                    worker = WorkerId::CrawlWorkerPool.as_str(),
                    queue = lane.as_str(),
                    error = %err,
                    "crawl worker failed job"
                );
            }
            drop(slot);
        });
    }
}

/// Fetches and records the HTTP result of one dispatched crawl.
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
    F: FetchFeedBody,
{
    #[tracing::instrument(
        name = "registry.crawl.worker.run",
        skip_all,
        fields(
            worker = WorkerId::CrawlWorkerPool.as_str(),
            job_id = %entry.job.job_id,
            queue = lane.as_str()
        )
    )]
    async fn run(
        self,
        entry: DispatchEntry,
        lane: CrawlJobQueueLane,
        ct: CancellationToken,
    ) -> WorkerResult<()> {
        let DispatchEntry { job, inflight } = entry;
        let job_id = job.job_id.clone();
        let feed_url = job.feed_url.clone();
        let trigger = job.trigger;
        let previous_state = self.db.find_crawl_state(&feed_url).await?;
        let request = job.fetch_request(previous_state.as_ref());

        let conditional = request.conditional.clone();
        let started_at = self.clock.now();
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
            outcome = self.fetcher.fetch_body(request) => outcome,
        };

        let finished_at = self.clock.now();
        let recorded = self
            .db
            .with_write_tx(async |tx| {
                let outcome = match outcome {
                    FeedBodyFetchOutcome::Fetched(body) => CrawlOutcome::Fetched {
                        response: body.response.into(),
                        body: tx.put_blob(&body.bytes, finished_at).await?,
                    },
                    FeedBodyFetchOutcome::NotModified(response) => {
                        CrawlOutcome::NotModified(response.into())
                    }
                    FeedBodyFetchOutcome::BodyReadFailed(failure) => CrawlOutcome::BodyReadFailed {
                        response: failure.response.into(),
                        failure: failure.failure,
                    },
                    FeedBodyFetchOutcome::FetchFailed(failure) => {
                        CrawlOutcome::FetchFailed(failure)
                    }
                };
                let result = CrawlResult {
                    job_id: job.job_id.clone(),
                    feed_url: job.feed_url.clone(),
                    started_at,
                    finished_at,
                    conditional,
                    outcome,
                };
                tx.insert_crawl_result(result).await?;
                tx.insert_crawl_job_crawl_requests(&job).await?;
                let event = CrawlJobFinishedEvent {
                    job_id: job.job_id,
                    request_ids: job.request_ids,
                };
                tx.record_event(event, finished_at).await
            })
            .await?;
        info!(
            job_id = %job_id,
            feed_url = feed_url.as_str(),
            queue = lane.as_str(),
            trigger = trigger.as_str(),
            duration_ms = (finished_at - started_at).num_milliseconds(),
            "crawl result recorded"
        );
        inflight.hand_off_to_projection();
        self.wake_publisher.publish(recorded);
        Ok(())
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
        use std::{future::ready, path::Path, sync::Arc};
        use synd_feed::{
            feed::service::{
                FeedBodyFetchOutcome, FeedFetchFailure, FeedFetchFailureKind, FeedFetchRequest,
                FetchFeedBody,
            },
            types::{FeedUrl, SubscriptionLabels},
        };
        use synd_support::time::SystemClock;
        use tokio_util::sync::CancellationToken;

        use crate::{
            RequestCrawlCommand, SubscriberId, Subscription,
            crawl::{
                inflight::InflightCrawls,
                job::CrawlJobTrigger,
                policy::CrawlPolicy,
                projection::CrawlCompletionProj,
                queue::DispatchEntry,
                request::CrawlRequestHandler,
                result::CrawlOutcome,
                scheduler::{CrawlScheduler, ScheduleContext},
                target_list::CrawlTargetState,
                worker::CrawlWorker,
            },
            event::{EventWakePublisher, EventWorker, JournalWorker, Trigger},
            handler::CommandHandler,
            sqlite::SqliteFeedRegistryDb,
        };

        struct Timeout;

        impl FetchFeedBody for Timeout {
            fn fetch_body(
                &self,
                _: FeedFetchRequest,
            ) -> impl Future<Output = FeedBodyFetchOutcome> + Send {
                ready(FeedBodyFetchOutcome::FetchFailed(FeedFetchFailure {
                    kind: FeedFetchFailureKind::Timeout,
                    message: "timeout".to_owned(),
                }))
            }
        }

        #[tokio::test]
        async fn completion_serves_only_the_requests_selected_for_the_job() -> anyhow::Result<()> {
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
                Timeout,
                EventWakePublisher::new(8),
                Arc::new(SystemClock),
            );
            let job = jobs.remove(0);
            let job_id = job.job_id.clone();
            let lane = job.trigger.queue_lane();
            let inflight = InflightCrawls::new();
            let claim = inflight
                .try_claim(&job.feed_url, &job.job_id)
                .expect("claim");
            worker
                .run(
                    DispatchEntry {
                        job,
                        inflight: claim,
                    },
                    lane,
                    CancellationToken::new(),
                )
                .await?;
            let result = db
                .db2
                .with_read_tx(async |tx| tx.find_crawl_result(&job_id).await)
                .await?
                .expect("recorded crawl");
            assert!(
                matches!(result.outcome, CrawlOutcome::FetchFailed(failure) if failure.kind == FeedFetchFailureKind::Timeout)
            );
            let pending = db
                .db2
                .with_read_tx(async |tx| tx.pending_crawl_requests().await)
                .await?;
            assert_eq!(pending.len(), 3);
            for id in [first, second, third] {
                assert!(pending.iter().any(|request| request.id == id));
            }
            assert!(inflight.contains(&result.feed_url));
            let mut projector = JournalWorker::new(
                db.db2.clone(),
                CrawlCompletionProj::new(inflight.clone()),
                Arc::new(SystemClock),
            );
            projector.react(Trigger::Wake).await?;
            assert!(!inflight.contains(&result.feed_url));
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
