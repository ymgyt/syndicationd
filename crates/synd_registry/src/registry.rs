use std::{collections::HashMap, sync::Arc, time::Duration};

use synd_feed::{
    feed::service::FeedService,
    types::{FeedMeta, FeedUrl},
};
use synd_support::time::{Clock, SystemClock};
use tokio_util::sync::CancellationToken;

use crate::{
    api::{ApiEventPublisher, ApiEventSubscriber},
    command::{
        CreateTimelineCommand, CreateTimelineOutput, RequestCrawlCommand, RequestCrawlOutput,
        SubscribeFeedCommand, SubscribeFeedOutput, UnsubscribeFeedCommand, UnsubscribeFeedOutput,
        UpdateTimelineCommand,
    },
    config::FeedRegistryConfig,
    crawl::{
        dispatch::{DispatchQueueReader, DispatchQueueWriter, InflightCrawls, dispatch_queue},
        dispatcher::CrawlDispatcher,
        request::CrawlRequestHandler,
        state::LastCrawlResult,
        target_list::CrawlTargetProj,
        worker::CrawlWorkerPool,
    },
    db::{BlobDb, CrawlStateDb, CrawlTargetDb, FeedDb, FeedRegistryDb, SubscriptionDb, TimelineDb},
    error::FeedRegistryError,
    event::{
        EventJournal, EventJournalAppend, EventLoop, EventWakePublisher, JournalWorker,
        PostCommitWorker, Projector, ReconcilerWorker, Sink, WorkerHandle, WorkerSet,
    },
    feed::FeedProj,
    handler::CommandHandler,
    query::{
        FeedEntriesPage, Subscriptions, SubscriptionsQuery, TimelineChangesPage,
        TimelineChangesQuery, TimelineEntriesPage, TimelineEntriesQuery, TimelinesQuery,
    },
    subscription::{SubHandler, SubscriberId},
    timeline::{FilterCompiler, Timeline, TimelineHandler, TimelineId, TimelineProj},
};

/// Builds a registry facade with shared dispatch channels and clock wiring.
pub(crate) struct FeedRegistryBuilder<S> {
    db: S,
    config: FeedRegistryConfig,
    event_dispatch: EventDispatch,
    clock: Arc<dyn Clock>,
    compiler: FilterCompiler,
}

impl<S> FeedRegistryBuilder<S>
where
    S: Clone,
{
    fn new(db: S, config: FeedRegistryConfig) -> Self {
        Self {
            db,
            config,
            event_dispatch: EventDispatch::new(config),
            clock: Arc::new(SystemClock),
            compiler: FilterCompiler::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    fn event_dispatch(&self) -> &EventDispatch {
        &self.event_dispatch
    }

    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    pub(crate) fn build(self) -> FeedRegistry<S> {
        let handlers = RegistryHandlers {
            subscriptions: SubHandler::new(
                self.db.clone(),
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

/// Command handlers owned by the registry facade.
#[derive(Clone)]
pub(crate) struct RegistryHandlers<S> {
    subscriptions: SubHandler<S>,
    crawl_requests: CrawlRequestHandler<S>,
    timelines: TimelineHandler<S>,
}

/// Facade for registry commands, queries, and API event subscriptions.
#[derive(Clone)]
pub struct FeedRegistry<S> {
    db: S,
    handlers: RegistryHandlers<S>,
    event_dispatch: EventDispatch,
}

impl<S> FeedRegistry<S>
where
    S: FeedRegistryDb,
    for<'tx> S::Tx<'tx>: EventJournalAppend + SubscriptionDb,
{
    pub(crate) fn builder(db: S, config: FeedRegistryConfig) -> FeedRegistryBuilder<S> {
        FeedRegistryBuilder::new(db, config)
    }

    pub fn subscribe_events(&self, subscriber_id: SubscriberId) -> ApiEventSubscriber {
        self.event_dispatch.api_events.subscribe(subscriber_id)
    }

    pub async fn subscribe(
        &self,
        command: SubscribeFeedCommand,
    ) -> Result<SubscribeFeedOutput, FeedRegistryError> {
        let handled = self.handlers.subscriptions.handle(command).await?;
        self.event_dispatch
            .wake_publisher
            .publish(handled.recorded_events);
        Ok(handled.output)
    }

    pub async fn unsubscribe(
        &self,
        command: UnsubscribeFeedCommand,
    ) -> Result<UnsubscribeFeedOutput, FeedRegistryError> {
        let handled = self.handlers.subscriptions.handle(command).await?;
        self.event_dispatch
            .wake_publisher
            .publish(handled.recorded_events);
        Ok(handled.output)
    }
}

impl<S> FeedRegistry<S>
where
    S: FeedRegistryDb,
    for<'tx> S::Tx<'tx>: CrawlTargetDb + EventJournalAppend,
{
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
}

impl<S> FeedRegistry<S>
where
    S: FeedRegistryDb,
    for<'tx> S::Tx<'tx>: BlobDb
        + CrawlStateDb
        + CrawlTargetDb
        + FeedDb
        + SubscriptionDb
        + TimelineDb
        + EventJournalAppend,
{
    pub fn start(db: S, config: FeedRegistryConfig, ct: CancellationToken) -> (Self, WorkerSet) {
        let builder = FeedRegistry::builder(db.clone(), config);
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
            TimelineProj::with_compiler(builder.compiler.clone()),
        );
        let registry = builder.build();

        (registry, workers)
    }
}

impl<S: FeedRegistryDb> FeedRegistry<S> {
    pub async fn list_subscriptions(
        &self,
        query: SubscriptionsQuery,
    ) -> Result<Subscriptions, FeedRegistryError> {
        Ok(self.db.list_subscriptions(query).await?)
    }

    /// Returns the last completed crawl for each requested URL that has a result.
    pub async fn list_last_crawl_results(
        &self,
        feed_urls: &[FeedUrl],
    ) -> Result<HashMap<FeedUrl, LastCrawlResult>, FeedRegistryError> {
        Ok(self.db.list_last_crawl_results(feed_urls).await?)
    }

    /// Lists the latest observed metadata for the requested feed URLs.
    pub async fn list_feed_metadata(
        &self,
        feed_urls: &[FeedUrl],
    ) -> Result<HashMap<FeedUrl, FeedMeta>, FeedRegistryError> {
        Ok(self.db.list_feed_metadata(feed_urls).await?)
    }

    /// Lists the first current entries for each URL, including empty pages.
    pub async fn list_feed_entries(
        &self,
        feed_urls: &[FeedUrl],
        limit_per_feed: usize,
    ) -> Result<HashMap<FeedUrl, FeedEntriesPage>, FeedRegistryError> {
        Ok(self.db.list_feed_entries(feed_urls, limit_per_feed).await?)
    }

    /// Lists the subscriber's timelines in name order.
    pub async fn list_timelines(
        &self,
        query: TimelinesQuery,
    ) -> Result<Vec<Timeline>, FeedRegistryError> {
        Ok(self.db.list_timelines(query).await?)
    }

    /// Gets a named timeline belonging to the subscriber.
    pub async fn get_timeline(
        &self,
        subscriber_id: &SubscriberId,
        timeline_id: TimelineId,
    ) -> Result<Timeline, FeedRegistryError> {
        self.db
            .load_timeline(subscriber_id, timeline_id)
            .await?
            .ok_or(FeedRegistryError::TimelineNotFound { timeline_id })
    }

    pub async fn list_timeline_entries(
        &self,
        query: TimelineEntriesQuery,
    ) -> Result<TimelineEntriesPage, FeedRegistryError> {
        Ok(self.db.list_timeline_entries(query).await?)
    }

    pub async fn list_timeline_changes(
        &self,
        query: TimelineChangesQuery,
    ) -> Result<TimelineChangesPage, FeedRegistryError> {
        Ok(self.db.list_timeline_changes(query).await?)
    }
}

impl<S> FeedRegistry<S>
where
    S: FeedRegistryDb,
    for<'tx> S::Tx<'tx>: TimelineDb,
{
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

struct WorkerSpawnCtx<S> {
    db: S,
    wake_publisher: EventWakePublisher,
    config: FeedRegistryConfig,
    ct: CancellationToken,
    clock: Arc<dyn Clock>,
}

impl<S> WorkerSpawnCtx<S>
where
    S: FeedRegistryDb,
{
    fn new(
        db: S,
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

    fn spawn_all(self, api_events: ApiEventPublisher, timelines: TimelineProj) -> WorkerSet
    where
        for<'tx> S::Tx<'tx>: BlobDb
            + CrawlStateDb
            + CrawlTargetDb
            + FeedDb
            + SubscriptionDb
            + TimelineDb
            + EventJournal
            + EventJournalAppend
            + Send,
    {
        let (dispatch_queue_writer, dispatch_queue_reader) = self.dispatch_queue();
        // Shared between the dispatcher (claims) and crawl jobs (releases).
        let inflight = InflightCrawls::new();

        WorkerSet::new(vec![
            self.spawn_crawl_target_projection(),
            self.spawn_crawl_dispatcher(dispatch_queue_writer, inflight),
            self.spawn_crawl_worker_pool(dispatch_queue_reader),
            self.spawn_feed_projection(),
            self.spawn_timeline_projection(timelines),
            self.spawn_api_event_publisher(api_events),
        ])
    }

    fn spawn_crawl_target_projection(&self) -> WorkerHandle
    where
        for<'tx> S::Tx<'tx>: CrawlTargetDb + SubscriptionDb + EventJournalAppend,
    {
        self.spawn_journal_worker(
            self.config.workers.crawl_target_projection_poll_interval,
            CrawlTargetProj::new(),
        )
    }

    fn spawn_feed_projection(&self) -> WorkerHandle
    where
        for<'tx> S::Tx<'tx>: BlobDb + FeedDb + EventJournalAppend,
    {
        self.spawn_journal_worker(
            self.config.workers.feed_projection_poll_interval,
            FeedProj::new(),
        )
    }

    fn spawn_timeline_projection(&self, timelines: TimelineProj) -> WorkerHandle
    where
        for<'tx> S::Tx<'tx>: TimelineDb + EventJournalAppend,
    {
        self.spawn_journal_worker(
            self.config.workers.timeline_projection_poll_interval,
            timelines,
        )
    }

    fn spawn_api_event_publisher(&self, api_events: ApiEventPublisher) -> WorkerHandle
    where
        for<'tx> S::Tx<'tx>: EventJournalAppend,
    {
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
    ) -> WorkerHandle
    where
        for<'tx> S::Tx<'tx>: CrawlTargetDb + Send,
    {
        let dispatcher =
            CrawlDispatcher::new(dispatch_queue_writer, inflight, self.config.crawl_dispatch);
        EventLoop::new(
            ReconcilerWorker::new(self.db.clone(), dispatcher, Arc::clone(&self.clock)),
            self.wake_publisher.clone(),
            self.config.workers.crawl_dispatcher_poll_interval,
            self.ct.clone(),
        )
        .spawn()
    }

    fn spawn_crawl_worker_pool(&self, dispatch_queue_reader: DispatchQueueReader) -> WorkerHandle
    where
        for<'tx> S::Tx<'tx>:
            BlobDb + CrawlStateDb + CrawlTargetDb + EventJournal + EventJournalAppend + Send,
    {
        let fetcher = Arc::new(FeedService::new(
            self.config.crawl_worker_pool.fetch.user_agent,
            self.config.crawl_worker_pool.fetch.max_body_bytes,
        ));
        CrawlWorkerPool::new(
            self.db.clone(),
            fetcher,
            self.wake_publisher.clone(),
            dispatch_queue_reader,
            self.config.crawl_worker_pool,
            self.ct.clone(),
            Arc::clone(&self.clock),
        )
        .spawn()
    }

    fn spawn_journal_worker<P>(&self, poll_interval: Duration, projector: P) -> WorkerHandle
    where
        P: Projector<S>,
        for<'tx> S::Tx<'tx>: EventJournalAppend,
    {
        EventLoop::new(
            JournalWorker::new(self.db.clone(), projector, Arc::clone(&self.clock)),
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
            self.wake_publisher.clone(),
            poll_interval,
            self.ct.clone(),
        )
        .spawn()
    }
}
