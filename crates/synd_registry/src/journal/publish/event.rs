use domain::event::{CrawlJobQueued, Event, Subscribed, TimelineEntryChanged, Unsubscribed};

use crate::journal::{
    CrawlJobQueuedEvent, EventInput, EventType, InternalEvent, InternalEventKind, ProcessorError,
    ProcessorResult, RegistryEvent, TimelineEntryChangedEvent,
};

impl EventInput for Event {
    const INTERESTS: &'static [EventType] = &[
        TimelineEntryChangedEvent::TYPE,
        Subscribed::TYPE,
        Unsubscribed::TYPE,
        CrawlJobQueuedEvent::TYPE,
    ];

    fn from_event(event: InternalEvent) -> ProcessorResult<Self> {
        match event.kind {
            InternalEventKind::TimelineEntryChanged(change) => Ok(Self::TimelineEntryChanged(
                TimelineEntryChanged::new(event.occurred_at, change.affected_timeline_ids),
            )),
            InternalEventKind::Subscribed(event) => Ok(Self::Subscribed(event)),
            InternalEventKind::Unsubscribed(event) => Ok(Self::Unsubscribed(event)),
            InternalEventKind::CrawlJobQueued(event) => Ok(Self::CrawlJobQueued(CrawlJobQueued {
                feed_url: event.feed_url,
            })),
            event => Err(ProcessorError::unexpected_input("api event", &event)),
        }
    }
}
