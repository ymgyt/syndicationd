use domain::entity::Update;
use feed::feed::service::FeedService;

use crate::{
    journal::{
        EventInput, EventType, FeedChangedEvent, FeedDiscoveredEvent, FeedFetchedEvent,
        InternalEvent, InternalEventKind, Processor, ProcessorError, ProcessorId, ProcessorResult,
        Projector, RegistryEvent,
    },
    sqlite::Transaction,
};

use super::{
    Feed, FeedId, FeedSource,
    pipeline::{Ctx, EntryBatch, Stage, default_pipeline},
    resolver::FeedResolver,
};

impl EventInput for FeedFetchedEvent {
    const INTERESTS: &'static [EventType] = &[Self::TYPE];

    fn from_event(event: InternalEvent) -> ProcessorResult<Self> {
        match event.kind {
            InternalEventKind::FeedFetched(fetched) => Ok(fetched),
            other => Err(ProcessorError::unexpected_input(
                "feed fetched event",
                &other,
            )),
        }
    }
}

/// Projects successful crawl results into feed state.
#[derive(Debug, Clone)]
pub struct FeedProj {
    resolver: FeedResolver,
}

impl FeedProj {
    pub(crate) fn new(resolver: FeedResolver) -> Self {
        Self { resolver }
    }
}

impl Processor for FeedProj {
    type Input = FeedFetchedEvent;

    fn id(&self) -> ProcessorId {
        ProcessorId::FeedProjection
    }
}

impl Projector for FeedProj {
    async fn project(
        &mut self,
        tx: &mut Transaction<'_>,
        input: Self::Input,
    ) -> ProcessorResult<Vec<InternalEvent>> {
        let bytes = tx.find_blob(input.body_blob).await?;
        let (inner, entries) = FeedService::parse_body(input.feed_url.clone(), &bytes[..])?;
        let existing = self
            .resolver
            .resolve_url_to_feed(tx, &input.feed_url)
            .await?;
        tx.with_savepoint(async |tx| {
            let (feed, event) = match existing {
                None => {
                    let feed = Feed::new(FeedId::generate(), inner);
                    let event = FeedDiscoveredEvent::from(&feed);
                    (feed, Some(InternalEvent::new(input.fetched_at, event)))
                }
                Some(mut feed) => match feed.update(inner) {
                    Update::Unchanged => (feed, None),
                    Update::Changed(()) => {
                        let event = FeedChangedEvent::from(&feed);
                        (feed, Some(InternalEvent::new(input.fetched_at, event)))
                    }
                },
            };
            let batch = EntryBatch {
                source: FeedSource::from(input),
                feed,
                entries,
            };
            let entry_events = default_pipeline().run(batch, &mut Ctx::new(tx)).await?;
            Ok(event.into_iter().chain(entry_events).collect())
        })
        .await
    }
}
