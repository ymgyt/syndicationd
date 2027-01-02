use domain::event::{
    CrawlJobQueued, Event, EventKind, Subscribed, TimelineEntryChanged, Unsubscribed,
};

use crate::journal::{
    CrawlJobQueuedEvent, EventInput, EventType, InternalEvent, InternalEventKind, ProcessorError,
    ProcessorResult, RegistryEvent,
};

impl EventInput for Event {
    const INTERESTS: &'static [EventType] = &[
        TimelineEntryChanged::TYPE,
        Subscribed::TYPE,
        Unsubscribed::TYPE,
        CrawlJobQueuedEvent::TYPE,
    ];

    fn from_event(event: InternalEvent) -> ProcessorResult<Self> {
        let kind = match event.kind {
            InternalEventKind::TimelineEntryChanged(change) => {
                EventKind::TimelineEntryChanged(change)
            }
            InternalEventKind::Subscribed(event) => EventKind::Subscribed(event),
            InternalEventKind::Unsubscribed(event) => EventKind::Unsubscribed(event),
            InternalEventKind::CrawlJobQueued(event) => EventKind::CrawlJobQueued(CrawlJobQueued {
                feed_url: event.feed_url,
            }),
            other => return Err(ProcessorError::unexpected_input("api event", &other)),
        };
        Ok(Self {
            occurred_at: event.occurred_at,
            kind,
        })
    }
}
