use std::sync::Arc;

use stdx::time::Clock;

use super::SubscriptionRequest;
use crate::{
    FeedId, RegistryDbError,
    crawl::request::{
        CrawlRequestAcceptor, CrawlRequestError, CrawlRequestInput, CrawlRequestKind,
    },
    feed::FeedResolver,
    journal::{
        EventInput, EventType, FeedDiscoveredEvent, InternalEvent, InternalEventKind, Processor,
        ProcessorError, ProcessorId, ProcessorResult, Projector, RegistryEvent,
        SubscriptionRequestedEvent,
    },
    sqlite::Transaction,
};

pub(crate) enum SubscriptionProjInput {
    SubscriptionRequested(SubscriptionRequestedEvent),
    FeedDiscovered(FeedDiscoveredEvent),
}

impl EventInput for SubscriptionProjInput {
    const INTERESTS: &'static [EventType] =
        &[SubscriptionRequestedEvent::TYPE, FeedDiscoveredEvent::TYPE];

    fn from_event(event: InternalEvent) -> ProcessorResult<Self> {
        match event.kind {
            InternalEventKind::SubscriptionRequested(event) => {
                Ok(Self::SubscriptionRequested(event))
            }
            InternalEventKind::FeedDiscovered(event) => Ok(Self::FeedDiscovered(event)),
            other => Err(ProcessorError::unexpected_input(
                "subscription projection event",
                &other,
            )),
        }
    }
}

/// Establishes subscriptions to known feeds and requests discovery of unknown URLs.
pub(crate) struct SubscriptionProj {
    clock: Arc<dyn Clock>,
    resolver: FeedResolver,
    acceptor: CrawlRequestAcceptor,
}

impl SubscriptionProj {
    pub(crate) fn new(clock: Arc<dyn Clock>, resolver: FeedResolver) -> Self {
        Self {
            clock,
            resolver,
            acceptor: CrawlRequestAcceptor,
        }
    }

    async fn subscription_requested(
        &self,
        tx: &mut Transaction<'_>,
        event: SubscriptionRequestedEvent,
    ) -> ProcessorResult<Vec<InternalEvent>> {
        let Some(request) = tx.pending_request_by_id(event.request_id).await? else {
            return Ok(Vec::new());
        };
        let event = match self
            .resolver
            .resolve_url_to_id(tx, &request.feed_url)
            .await?
        {
            Some(feed_id) => self.subscribe(tx, request, feed_id).await?,
            None => self.request_initial_crawl(tx, request).await?,
        };
        Ok(vec![event])
    }

    async fn feed_discovered(
        &self,
        tx: &mut Transaction<'_>,
        event: FeedDiscoveredEvent,
    ) -> ProcessorResult<Vec<InternalEvent>> {
        let requests = tx.pending_requests_for_url(&event.feed_url).await?;
        let mut events = Vec::with_capacity(requests.len());
        for request in requests {
            events.push(self.subscribe(tx, request, event.feed_id).await?);
        }
        Ok(events)
    }

    async fn subscribe(
        &self,
        tx: &mut Transaction<'_>,
        request: SubscriptionRequest,
        feed_id: FeedId,
    ) -> ProcessorResult<InternalEvent> {
        let id = request.id;
        let (subscription, event) = request.fulfill(feed_id, self.clock.now());
        tx.insert_subscription(&subscription).await?;
        tx.fulfill_subscription_request(id, subscription.feed_id)
            .await?;
        Ok(event)
    }

    async fn request_initial_crawl(
        &self,
        tx: &mut Transaction<'_>,
        request: SubscriptionRequest,
    ) -> ProcessorResult<InternalEvent> {
        let input = CrawlRequestInput::builder()
            .url(request.feed_url)
            .kind(CrawlRequestKind::Initial)
            .requested_at(self.clock.now())
            .build();
        let (crawl_id, event) =
            self.acceptor
                .accept(tx, input)
                .await
                .map_err(|error| match error {
                    CrawlRequestError::Db(error) => error,
                    CrawlRequestError::Rejected(reason) => {
                        RegistryDbError::invariant(reason.to_string())
                    }
                })?;
        tx.record_subscription_crawl(request.id, crawl_id).await?;
        Ok(event)
    }
}

impl Processor for SubscriptionProj {
    type Input = SubscriptionProjInput;

    fn id(&self) -> ProcessorId {
        ProcessorId::SubscriptionProjection
    }
}

impl Projector for SubscriptionProj {
    async fn project(
        &mut self,
        tx: &mut Transaction<'_>,
        input: Self::Input,
    ) -> ProcessorResult<Vec<InternalEvent>> {
        tx.with_savepoint(async |tx| match input {
            SubscriptionProjInput::SubscriptionRequested(event) => {
                self.subscription_requested(tx, event).await
            }
            SubscriptionProjInput::FeedDiscovered(event) => self.feed_discovered(tx, event).await,
        })
        .await
    }
}
