use std::sync::Arc;

use chrono::{DateTime, Utc};
use synd_support::time::Clock;

use super::{Subscription, SubscriptionRequest};
use crate::{
    FeedId, RegistryDbError,
    crawl::request::{
        CrawlRequestAcceptor, CrawlRequestError, CrawlRequestInput, CrawlRequestKind,
    },
    event::{
        Event, EventInput, EventType, Processor, ProcessorError, ProcessorId, ProcessorResult,
        Projector, RegistryEvent, SubscriptionRequestedEvent,
    },
    feed::FeedResolver,
    sqlite::db2::Transaction,
};

impl EventInput for SubscriptionRequestedEvent {
    const INTERESTS: &'static [EventType] = &[Self::TYPE];

    fn from_event(event: Event, _: DateTime<Utc>) -> ProcessorResult<Self> {
        match event {
            Event::SubscriptionRequested(requested) => Ok(requested),
            other => Err(ProcessorError::unexpected_input(
                "subscription requested event",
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
    pub(crate) fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            resolver: FeedResolver,
            acceptor: CrawlRequestAcceptor,
        }
    }

    async fn subscribe(
        &self,
        tx: &mut Transaction<'_>,
        request: SubscriptionRequest,
        feed_id: FeedId,
    ) -> ProcessorResult<Vec<Event>> {
        let id = request.id;
        let (subscription, event) = Subscription::create(request, feed_id, self.clock.now());
        tx.insert_subscription(&subscription, feed_id).await?;
        tx.fulfill_subscription_request(id, feed_id).await?;
        Ok(vec![event.into()])
    }

    async fn request_initial_crawl(
        &self,
        tx: &mut Transaction<'_>,
        request: SubscriptionRequest,
    ) -> ProcessorResult<Vec<Event>> {
        let input = CrawlRequestInput::builder()
            .url(request.key.feed_url)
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
        Ok(vec![event.into()])
    }
}

impl Processor for SubscriptionProj {
    type Input = SubscriptionRequestedEvent;

    fn id(&self) -> ProcessorId {
        ProcessorId::SubscriptionProjection
    }
}

impl Projector for SubscriptionProj {
    async fn project(
        &mut self,
        tx: &mut Transaction<'_>,
        event: Self::Input,
    ) -> ProcessorResult<Vec<Event>> {
        let Some(request) = tx.pending_request_by_id(event.request_id).await? else {
            return Ok(Vec::new());
        };
        let feed = self.resolver.resolve_url(tx, &request.key.feed_url).await?;
        tx.with_savepoint(async |tx| match feed {
            Some(feed) => self.subscribe(tx, request, feed.id()).await,
            None => self.request_initial_crawl(tx, request).await,
        })
        .await
    }
}
