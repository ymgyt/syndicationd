use std::{collections::HashMap, sync::Arc, time::Duration};

use domain::{
    Entry,
    feed::{Feed, FeedUrl},
    subscription::{Subscription, SubscriptionId},
    timeline::{Timeline, TimelineId},
};
use feed::feed::service::FeedService;
use stdx::time::{Clock, SystemClock};
use tokio_util::sync::CancellationToken;

use crate::{
    cel::CelCompiler,
    command::{
        CreateTimelineCommand, CreateTimelineOutput, DeleteTimelineCommand, RequestCrawlCommand,
        RequestCrawlOutput, SubscribeCommand, SubscribeOutput, UnsubscribeCommand,
        UnsubscribeOutput, UpdateTimelineCommand,
    },
    config::FeedRegistryConfig,
    crawl::{
        dispatcher::CrawlDispatcher,
        inflight::InflightCrawls,
        projection::CrawlCompletionProj,
        queue::{DispatchQueueReader, DispatchQueueWriter, dispatch_queue},
        request::CrawlRequestHandler,
        state::LastCrawlResult,
        target_list::CrawlTargetProj,
        worker::{CrawlWorker, CrawlWorkerPool},
    },
    db::Db,
    error::FeedRegistryError,
    feed::{FeedId, FeedProj, FeedResolver},
    handler::CommandHandler,
    journal::{
        EventLoop, EventWakePublisher, JournalWorker, PostCommitWorker, Projector,
        ReconcilerWorker, Sink, WorkerHandle, WorkerSet,
        publish::{ApiEventPublisher, ApiEventSubscriber},
    },
    query::{
        Connection, FeedEntriesQuery, SubscriptionsQuery, TimelineEntriesQuery,
        TimelineEntryChangesPage, TimelineEntryChangesQuery, TimelinesQuery,
    },
    subscription::{SubscriptionHandler, SubscriptionProj},
    timeline::{TimelineHandler, TimelineProj},
};

/// Builds a registry facade with shared dispatch channels and clock wiring.
struct FeedRegistryBuilder {
    db: Db,
    config: FeedRegistryConfig,
    event_dispatch: EventDispatch,
    clock: Arc<dyn Clock>,
    compiler: CelCompiler,
    resolver: FeedResolver,
}

impl FeedRegistryBuilder {
    fn new(db: Db, config: FeedRegistryConfig) -> Self {
        Self {
            db,
            config,
            event_dispatch: EventDispatch::new(config),
            clock: Arc::new(SystemClock),
            compiler: CelCompiler::default(),
            resolver: FeedResolver::new(),
        }
    }

    fn event_dispatch(&self) -> &EventDispatch {
        &self.event_dispatch
    }

    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    fn build(self) -> FeedRegistry {
        let handlers = RegistryHandlers {
            subscriptions: SubscriptionHandler::new(
                self.db.clone(),
                self.resolver,
                self.config.default_crawl_policy,
                Arc::clone(&self.clock),
            ),
            crawl_requests: CrawlRequestHandler::new(self.db.clone(), Arc::clone(&self.clock)),
            timelines: TimelineHandler::new(
                self.db.clone(),
                Arc::clone(&self.clock),
                self.compiler,
            ),
        };

        FeedRegistry {
            db: self.db,
            handlers,
            event_dispatch: self.event_dispatch,
        }
    }
}

/// Handlers owned by the registry facade.
#[derive(Clone)]
pub(crate) struct RegistryHandlers {
    subscriptions: SubscriptionHandler,
    crawl_requests: CrawlRequestHandler,
    timelines: TimelineHandler,
}

/// Facade for registry commands, queries, and API event subscriptions.
#[derive(Clone)]
pub struct FeedRegistry {
    db: Db,
    handlers: RegistryHandlers,
    event_dispatch: EventDispatch,
}

impl FeedRegistry {
    pub fn subscribe_events(&self) -> ApiEventSubscriber {
        self.event_dispatch.api_events.subscribe()
    }

    pub async fn subscribe(
        &self,
        command: SubscribeCommand,
    ) -> Result<SubscribeOutput, FeedRegistryError> {
        let handled = self.handlers.subscriptions.handle(command).await?;
        self.event_dispatch
            .wake_publisher
            .publish(handled.recorded_events);
        Ok(handled.output)
    }

    pub async fn unsubscribe(
        &self,
        command: UnsubscribeCommand,
    ) -> Result<UnsubscribeOutput, FeedRegistryError> {
        let handled = self.handlers.subscriptions.handle(command).await?;
        self.event_dispatch
            .wake_publisher
            .publish(handled.recorded_events);
        Ok(handled.output)
    }

    pub async fn request_crawl(
        &self,
        command: RequestCrawlCommand,
    ) -> Result<RequestCrawlOutput, FeedRegistryError> {
        let handled = self.handlers.crawl_requests.handle(command).await?;
        self.event_dispatch
            .wake_publisher
            .publish(handled.recorded_events);
        Ok(handled.output)
    }

    pub fn start(db: Db, config: FeedRegistryConfig, ct: CancellationToken) -> (Self, WorkerSet) {
        let builder = FeedRegistryBuilder::new(db.clone(), config);
        let event_dispatch = builder.event_dispatch();
        let workers = WorkerSpawnCtx::new(
            db,
            event_dispatch.wake_publisher.clone(),
            config,
            ct,
            Arc::clone(builder.clock()),
        )
        .spawn_all(
            event_dispatch.api_events.clone(),
            builder.compiler.clone(),
            builder.resolver.clone(),
        );
        let registry = builder.build();

        (registry, workers)
    }

    /// Returns the requested subscriptions, omitting IDs that are no longer present.
    pub async fn batch_get_subscriptions(
        &self,
        ids: &[SubscriptionId],
    ) -> Result<HashMap<SubscriptionId, Subscription>, FeedRegistryError> {
        Ok(self.db.batch_get_subscriptions(ids).await?)
    }

    /// Returns current subscriptions keyed by feed ID, omitting unsubscribed feeds.
    pub async fn batch_get_subscriptions_by_feed_id(
        &self,
        feed_ids: &[FeedId],
    ) -> Result<HashMap<FeedId, Subscription>, FeedRegistryError> {
        Ok(self.db.batch_get_subscriptions_by_feed_id(feed_ids).await?)
    }

    pub async fn list_subscriptions(
        &self,
        query: SubscriptionsQuery,
    ) -> Result<Connection<Subscription>, FeedRegistryError> {
        self.handlers.subscriptions.list_subscriptions(query).await
    }

    /// Returns the last completed crawl for each requested URL that has a result.
    pub async fn list_last_crawl_results(
        &self,
        feed_urls: &[FeedUrl],
    ) -> Result<HashMap<FeedUrl, LastCrawlResult>, FeedRegistryError> {
        Ok(self.db.list_last_crawl_results(feed_urls).await?)
    }

    /// Returns requested feeds with their latest stored snapshot.
    pub async fn batch_get_feeds(
        &self,
        feed_ids: &[FeedId],
    ) -> Result<HashMap<FeedId, Feed>, FeedRegistryError> {
        Ok(self.db.batch_get_feeds(feed_ids).await?)
    }

    /// Lists current entries for one feed in the requested order.
    pub async fn list_feed_entries(
        &self,
        query: FeedEntriesQuery,
    ) -> Result<Connection<Entry>, FeedRegistryError> {
        Ok(self.db.list_feed_entries(query).await?)
    }

    /// Lists active timelines in the requested order.
    pub async fn list_timelines(
        &self,
        query: TimelinesQuery,
    ) -> Result<Connection<Timeline>, FeedRegistryError> {
        Ok(self.db.list_timelines(query).await?)
    }

    /// Returns requested timelines, omitting missing and logically deleted IDs.
    pub async fn batch_get_timelines(
        &self,
        ids: &[TimelineId],
    ) -> Result<HashMap<TimelineId, Timeline>, FeedRegistryError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        Ok(self.db.batch_get_timelines(ids).await?)
    }

    pub async fn list_timeline_entries(
        &self,
        query: TimelineEntriesQuery,
    ) -> Result<Connection<Entry>, FeedRegistryError> {
        Ok(self.db.list_timeline_entries(query).await?)
    }

    pub async fn list_timeline_entry_changes(
        &self,
        query: TimelineEntryChangesQuery,
    ) -> Result<TimelineEntryChangesPage, FeedRegistryError> {
        Ok(self.db.list_timeline_entry_changes(query).await?)
    }

    pub async fn create_timeline(
        &self,
        command: CreateTimelineCommand,
    ) -> Result<CreateTimelineOutput, FeedRegistryError> {
        let handled = self.handlers.timelines.handle(command).await?;
        self.event_dispatch
            .wake_publisher
            .publish(handled.recorded_events);
        Ok(handled.output)
    }

    /// Updates the timeline definition. Omitted fields retain their current values.
    pub async fn update_timeline(
        &self,
        command: UpdateTimelineCommand,
    ) -> Result<(), FeedRegistryError> {
        let handled = self.handlers.timelines.handle(command).await?;
        self.event_dispatch
            .wake_publisher
            .publish(handled.recorded_events);
        Ok(())
    }

    /// Deletes the timeline and releases its name when the command commits.
    pub async fn delete_timeline(&self, timeline_id: TimelineId) -> Result<(), FeedRegistryError> {
        let handled = self
            .handlers
            .timelines
            .handle(DeleteTimelineCommand { timeline_id })
            .await?;
        self.event_dispatch
            .wake_publisher
            .publish(handled.recorded_events);
        Ok(())
    }
}

/// Channels shared by registry commands and post-commit event workers.
#[derive(Clone)]
struct EventDispatch {
    api_events: ApiEventPublisher,
    wake_publisher: EventWakePublisher,
}

impl EventDispatch {
    fn new(config: FeedRegistryConfig) -> Self {
        Self {
            api_events: ApiEventPublisher::default(),
            wake_publisher: EventWakePublisher::new(config.event_wake_channel_capacity),
        }
    }
}

struct WorkerSpawnCtx {
    db: Db,
    wake_publisher: EventWakePublisher,
    config: FeedRegistryConfig,
    ct: CancellationToken,
    clock: Arc<dyn Clock>,
}

impl WorkerSpawnCtx {
    fn new(
        db: Db,
        wake_publisher: EventWakePublisher,
        config: FeedRegistryConfig,
        ct: CancellationToken,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            db,
            wake_publisher,
            config,
            ct,
            clock,
        }
    }

    fn spawn_all(
        self,
        api_events: ApiEventPublisher,
        compiler: CelCompiler,
        resolver: FeedResolver,
    ) -> WorkerSet {
        let (dispatch_queue_writer, dispatch_queue_reader) = self.dispatch_queue();
        let inflight = InflightCrawls::new();

        WorkerSet::new(vec![
            self.spawn_crawl_target_projection(),
            self.spawn_crawl_dispatcher(dispatch_queue_writer, inflight.clone()),
            self.spawn_journal_worker(
                self.config
                    .workers
                    .crawl_completion_projection_poll_interval,
                CrawlCompletionProj::new(inflight),
            ),
            self.spawn_crawl_worker_pool(dispatch_queue_reader),
            self.spawn_feed_projection(FeedProj::new(resolver.clone())),
            self.spawn_journal_worker(
                self.config.workers.subscription_projection_poll_interval,
                SubscriptionProj::new(self.clock.clone(), resolver),
            ),
            self.spawn_timeline_projection(compiler),
            self.spawn_api_event_publisher(api_events),
        ])
    }

    fn spawn_crawl_target_projection(&self) -> WorkerHandle {
        self.spawn_journal_worker(
            self.config.workers.crawl_target_projection_poll_interval,
            CrawlTargetProj::new(Arc::clone(&self.clock)),
        )
    }

    fn spawn_feed_projection(&self, projector: FeedProj) -> WorkerHandle {
        self.spawn_journal_worker(self.config.workers.feed_projection_poll_interval, projector)
    }

    fn spawn_timeline_projection(&self, compiler: CelCompiler) -> WorkerHandle {
        self.spawn_journal_worker(
            self.config.workers.timeline_projection_poll_interval,
            TimelineProj::new(Arc::clone(&self.clock), compiler),
        )
    }

    fn spawn_api_event_publisher(&self, api_events: ApiEventPublisher) -> WorkerHandle {
        self.spawn_post_commit_worker(
            self.config.workers.api_event_publisher_poll_interval,
            api_events,
        )
    }

    fn dispatch_queue(&self) -> (DispatchQueueWriter, DispatchQueueReader) {
        dispatch_queue(self.config.crawl_worker_pool.max_running_jobs.max(1))
    }

    fn spawn_crawl_dispatcher(
        &self,
        dispatch_queue_writer: DispatchQueueWriter,
        inflight: InflightCrawls,
    ) -> WorkerHandle {
        let dispatcher = CrawlDispatcher::new(
            self.db.clone(),
            Arc::clone(&self.clock),
            dispatch_queue_writer,
            inflight,
            self.config.crawl_dispatch,
        );
        EventLoop::new(
            ReconcilerWorker::new(dispatcher, Arc::clone(&self.clock)),
            Arc::clone(&self.clock),
            self.wake_publisher.clone(),
            self.config.workers.crawl_dispatcher_poll_interval,
            self.ct.clone(),
        )
        .spawn()
    }

    fn spawn_crawl_worker_pool(&self, dispatch_queue_reader: DispatchQueueReader) -> WorkerHandle {
        let fetcher = Arc::new(FeedService::new(
            self.config.crawl_worker_pool.fetch.user_agent,
            self.config.crawl_worker_pool.fetch.max_body_bytes,
        ));
        let worker = CrawlWorker::new(
            self.db.clone(),
            fetcher,
            self.wake_publisher.clone(),
            Arc::clone(&self.clock),
        );
        CrawlWorkerPool::new(
            worker,
            dispatch_queue_reader,
            self.config.crawl_worker_pool,
            self.ct.clone(),
        )
        .spawn()
    }

    fn spawn_journal_worker<P: Projector>(
        &self,
        poll_interval: Duration,
        projector: P,
    ) -> WorkerHandle {
        EventLoop::new(
            JournalWorker::new(self.db.clone(), projector),
            Arc::clone(&self.clock),
            self.wake_publisher.clone(),
            poll_interval,
            self.ct.clone(),
        )
        .spawn()
    }

    fn spawn_post_commit_worker<P>(&self, poll_interval: Duration, processor: P) -> WorkerHandle
    where
        P: Sink,
    {
        EventLoop::new(
            PostCommitWorker::new(self.db.clone(), processor),
            Arc::clone(&self.clock),
            self.wake_publisher.clone(),
            poll_interval,
            self.ct.clone(),
        )
        .spawn()
    }
}
