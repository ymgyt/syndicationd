use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synd_domain::{
    FeedId, SubscriptionId,
    event::{CrawlJobQueued, TimelineChanged},
    feed::FeedUrl,
};

use crate::journal::{
    CrawlJobQueuedEvent, Event, EventInput, EventType, ProcessorError, ProcessorResult,
    RegistryEvent, SubscribedEvent, TimelineChangedEvent,
};

/// Public event contract exposed through the API stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApiEvent {
    TimelineChanged(TimelineChanged),
    SubscriptionStateChanged(ApiSubscriptionStateChanged),
    CrawlJobQueued(CrawlJobQueued),
}

impl EventInput for ApiEvent {
    const INTERESTS: &'static [EventType] = &[
        TimelineChangedEvent::TYPE,
        SubscribedEvent::TYPE,
        CrawlJobQueuedEvent::TYPE,
    ];

    fn from_event(event: Event, occurred_at: Timestamp) -> ProcessorResult<Self> {
        match event {
            Event::TimelineChanged(event) => Ok(Self::TimelineChanged(TimelineChanged::new(
                occurred_at,
                event.affected_timeline_ids,
            ))),
            Event::Subscribed(event) => Ok(Self::SubscriptionStateChanged(
                ApiSubscriptionStateChanged {
                    feed_url: event.feed_url,
                    state: SubscriptionState::Subscribed {
                        subscription_id: event.subscription_id,
                        feed_id: event.feed_id,
                        subscribed_at: event.subscribed_at,
                    },
                },
            )),
            Event::CrawlJobQueued(event) => Ok(Self::CrawlJobQueued(CrawlJobQueued {
                feed_url: event.feed_url,
            })),
            event => Err(ProcessorError::unexpected_input("api event", &event)),
        }
    }
}

/// A change to the subscription for a feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiSubscriptionStateChanged {
    pub feed_url: FeedUrl,
    pub state: SubscriptionState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubscriptionState {
    Subscribed {
        subscription_id: SubscriptionId,
        feed_id: FeedId,
        subscribed_at: Timestamp,
    },
}
