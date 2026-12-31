use jiff::Timestamp;
use synd_domain::entity::Update;
use synd_feed::feed::service::FeedService;

use crate::{
    event::{
        Event, EventInput, EventType, FeedChangedEvent, FeedDiscoveredEvent, FeedFetchedEvent,
        Processor, ProcessorError, ProcessorId, ProcessorResult, Projector, RegistryEvent,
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

    fn from_event(event: Event, _: Timestamp) -> ProcessorResult<Self> {
        match event {
            Event::FeedFetched(fetched) => Ok(fetched),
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
    ) -> ProcessorResult<Vec<Event>> {
        let bytes = tx.find_blob(input.body_blob).await?;
        let (inner, entries) = FeedService::parse_body(input.feed_url.clone(), &bytes[..])?;
        let feed_id = self.resolver.resolve_url(tx, &input.feed_url).await?;
        tx.with_savepoint(async |tx| {
            let (feed, event) = match feed_id {
                None => {
                    let feed = Feed::new(FeedId::generate(), inner);
                    let event = FeedDiscoveredEvent::from(&feed);
                    tx.insert_feed(&feed).await?;
                    (feed, Some(Event::from(event)))
                }
                Some(id) => match tx.get_feed(id).await?.update(inner) {
                    Update::Unchanged(feed) => (feed, None),
                    Update::Changed(feed) => {
                        let event = FeedChangedEvent::from(&feed);
                        (feed, Some(Event::from(event)))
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
