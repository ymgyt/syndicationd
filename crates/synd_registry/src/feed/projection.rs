use chrono::{DateTime, Utc};

use crate::{
    event::{
        Event, EventInput, EventType, FeedFetchedEvent, Processor, ProcessorError, ProcessorId,
        ProcessorResult, Projector, RegistryEvent,
    },
    feed::FeedSource,
    sqlite::db2,
};

use super::pipeline::{Ctx, FeedBody, Stage, default_pipeline};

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
pub struct FeedProj;

impl FeedProj {
    /// Creates a feed projection processor.
    pub fn new() -> Self {
        Self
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
        tx: &mut db2::Transaction<'_>,
        input: Self::Input,
    ) -> ProcessorResult<Vec<Event>> {
        let source = FeedSource::from(input);
        let bytes = tx.find_blob(source.body_blob).await?;
        default_pipeline()
            .run(FeedBody { source, bytes }, &mut Ctx::new(tx))
            .await
    }
}
