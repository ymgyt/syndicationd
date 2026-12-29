use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use synd_feed::types::FeedUrl;

use crate::{
    event::{
        CrawlJobQueuedEvent, Event, EventInput, EventType, FeedSubscribedEvent, ProcessorError,
        ProcessorResult, RegistryEvent, SubscriptionRequestedEvent, TimelineChangedEvent,
    },
    subscription::SubscriberId,
    timeline::TimelineId,
};

/// Public event contract exposed through the API stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApiEvent {
    TimelineChanged(ApiTimelineChanged),
    SubscriptionStateChanged(ApiSubscriptionStateChanged),
    CrawlJobQueued(ApiCrawlJobQueued),
}

impl ApiEvent {
    pub(super) fn is_for(&self, subscriber: &SubscriberId) -> bool {
        match self {
            Self::TimelineChanged(event) => &event.subscriber_id == subscriber,
            Self::SubscriptionStateChanged(event) => &event.subscriber_id == subscriber,
            Self::CrawlJobQueued(_) => true,
        }
    }
}

impl EventInput for ApiEvent {
    const INTERESTS: &'static [EventType] = &[
        TimelineChangedEvent::TYPE,
        SubscriptionRequestedEvent::TYPE,
        FeedSubscribedEvent::TYPE,
        CrawlJobQueuedEvent::TYPE,
    ];

    fn from_event(event: Event, occurred_at: DateTime<Utc>) -> ProcessorResult<Self> {
        match event {
            Event::TimelineChanged(event) => Ok(Self::TimelineChanged(ApiTimelineChanged::new(
                event.subscriber_id,
                occurred_at,
                event.affected_feeds,
                event.affected_timeline_ids,
            ))),
            Event::SubscriptionRequested(event) => Ok(Self::SubscriptionStateChanged(
                ApiSubscriptionStateChanged {
                    subscriber_id: event.subscription.subscriber_id,
                    feed_url: event.subscription.feed_url,
                    state: SubscriptionState::Requested {
                        requested_at: occurred_at,
                    },
                },
            )),
            Event::FeedSubscribed(event) => Ok(Self::SubscriptionStateChanged(
                ApiSubscriptionStateChanged {
                    subscriber_id: event.subscription.subscriber_id,
                    feed_url: event.subscription.feed_url,
                    state: SubscriptionState::Subscribed {
                        subscribed_at: event.subscribed_at,
                    },
                },
            )),
            Event::CrawlJobQueued(event) => Ok(Self::CrawlJobQueued(ApiCrawlJobQueued {
                feed_url: event.feed_url,
            })),
            event => Err(ProcessorError::unexpected_input("api event", &event)),
        }
    }
}

/// A change to one subscriber's relationship with a feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiSubscriptionStateChanged {
    pub subscriber_id: SubscriberId,
    pub feed_url: FeedUrl,
    pub state: SubscriptionState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubscriptionState {
    Requested { requested_at: DateTime<Utc> },
    Subscribed { subscribed_at: DateTime<Utc> },
}

/// Queue progress is visible to all subscribers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiCrawlJobQueued {
    pub feed_url: FeedUrl,
}

/// API stream payload emitted when a timeline's visible contents change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiTimelineChanged {
    pub subscriber_id: SubscriberId,
    pub changed_at: DateTime<Utc>,
    pub affected_feeds: Vec<FeedUrl>,
    #[serde(default)]
    pub affected_timeline_ids: Vec<TimelineId>,
}

impl ApiTimelineChanged {
    pub fn new(
        subscriber_id: SubscriberId,
        changed_at: DateTime<Utc>,
        affected_feeds: Vec<FeedUrl>,
        affected_timeline_ids: Vec<TimelineId>,
    ) -> Self {
        Self {
            subscriber_id,
            changed_at,
            affected_feeds,
            affected_timeline_ids,
        }
    }
}
