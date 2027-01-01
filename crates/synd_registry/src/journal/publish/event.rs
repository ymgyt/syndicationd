use domain::event::{CrawlJobQueued, Event, Subscribed, TimelineChanged, Unsubscribed};
use jiff::Timestamp;

use crate::journal::{
    CrawlJobQueuedEvent, EventInput, EventType, InternalEvent, ProcessorError, ProcessorResult,
    RegistryEvent, TimelineChangedEvent,
};

impl EventInput for Event {
    const INTERESTS: &'static [EventType] = &[
        TimelineChangedEvent::TYPE,
        Subscribed::TYPE,
        Unsubscribed::TYPE,
        CrawlJobQueuedEvent::TYPE,
    ];

    fn from_event(event: InternalEvent, occurred_at: Timestamp) -> ProcessorResult<Self> {
        match event {
            InternalEvent::TimelineChanged(event) => Ok(Self::TimelineChanged(
                TimelineChanged::new(occurred_at, event.affected_timeline_ids),
            )),
            InternalEvent::Subscribed(event) => Ok(Self::Subscribed(event)),
            InternalEvent::Unsubscribed(event) => Ok(Self::Unsubscribed(event)),
            InternalEvent::CrawlJobQueued(event) => Ok(Self::CrawlJobQueued(CrawlJobQueued {
                feed_url: event.feed_url,
            })),
            event => Err(ProcessorError::unexpected_input("api event", &event)),
        }
    }
}
