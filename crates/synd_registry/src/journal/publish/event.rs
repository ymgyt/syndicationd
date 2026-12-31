use jiff::Timestamp;
use synd_domain::event::{
    CrawlJobQueued, Event, SubscriptionState, SubscriptionStateChanged, TimelineChanged,
};

use crate::journal::{
    CrawlJobQueuedEvent, EventInput, EventType, InternalEvent, ProcessorError, ProcessorResult,
    RegistryEvent, SubscribedEvent, TimelineChangedEvent,
};

impl EventInput for Event {
    const INTERESTS: &'static [EventType] = &[
        TimelineChangedEvent::TYPE,
        SubscribedEvent::TYPE,
        CrawlJobQueuedEvent::TYPE,
    ];

    fn from_event(event: InternalEvent, occurred_at: Timestamp) -> ProcessorResult<Self> {
        match event {
            InternalEvent::TimelineChanged(event) => Ok(Self::TimelineChanged(
                TimelineChanged::new(occurred_at, event.affected_timeline_ids),
            )),
            InternalEvent::Subscribed(event) => {
                Ok(Self::SubscriptionStateChanged(SubscriptionStateChanged {
                    feed_url: event.feed_url,
                    state: SubscriptionState::Subscribed {
                        subscription_id: event.subscription_id,
                        feed_id: event.feed_id,
                        subscribed_at: event.subscribed_at,
                    },
                }))
            }
            InternalEvent::CrawlJobQueued(event) => Ok(Self::CrawlJobQueued(CrawlJobQueued {
                feed_url: event.feed_url,
            })),
            event => Err(ProcessorError::unexpected_input("api event", &event)),
        }
    }
}
