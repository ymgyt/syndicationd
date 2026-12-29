use chrono::{DateTime, Utc};
use synd_feed::feed::service::FeedService;

use crate::{
    event::{
        Event, EventInput, EventType, FeedFetchedEvent, Processor, ProcessorError, ProcessorId,
        ProcessorResult, Projector, RegistryEvent,
    },
    sqlite::Transaction,
};

use super::{
    Feed, FeedSource,
    pipeline::{Ctx, EntryBatch, Stage, default_pipeline},
    resolver::FeedResolver,
};

impl EventInput for FeedFetchedEvent {
    const INTERESTS: &'static [EventType] = &[Self::TYPE];

    fn from_event(event: Event, _: DateTime<Utc>) -> ProcessorResult<Self> {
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
    /// Creates a feed projection processor.
    pub fn new() -> Self {
        Self {
            resolver: FeedResolver,
        }
    }
}

impl Default for FeedProj {
    fn default() -> Self {
        Self::new()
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
        let (meta, entries) = FeedService::parse_body(input.feed_url.clone(), &bytes[..])?;
        let feed_id = self.resolver.resolve_url(tx, &input.feed_url).await?;
        tx.with_savepoint(async |tx| {
            let (feed, event) = match feed_id {
                None => {
                    let (feed, event) = Feed::create(meta);
                    tx.insert_feed(&feed).await?;
                    (feed, Some(Event::from(event)))
                }
                Some(id) => {
                    let feed = tx.get_feed(id).await?;
                    let (feed, event) = feed.update(meta);
                    (feed, event.map(Event::from))
                }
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
