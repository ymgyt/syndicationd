use domain::{
    FeedId, SubscriptionId,
    event::{SubscriptionState, SubscriptionStateChanged},
    feed::FeedUrl,
    subscription::SubscriptionRequestId,
};
use jiff::Timestamp;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(from = "GraphqlEvent")]
pub enum Event {
    EventsReady,
    TimelineChanged(TimelineChangeEvent),
    SubscriptionStateChanged(SubscriptionStateChanged),
    CrawlJobQueued { feed_url: FeedUrl },
}

#[derive(Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
enum GraphqlEvent {
    EventsReady,
    TimelineChanged(TimelineChangeEvent),
    Subscribed {
        subscription_id: SubscriptionId,
        feed_id: FeedId,
        request_id: SubscriptionRequestId,
        subscribed_at: Timestamp,
    },
    Unsubscribed {
        subscription_id: SubscriptionId,
        feed_id: FeedId,
    },
    CrawlJobQueued {
        feed_url: FeedUrl,
    },
}

impl From<GraphqlEvent> for Event {
    fn from(event: GraphqlEvent) -> Self {
        match event {
            GraphqlEvent::EventsReady => Self::EventsReady,
            GraphqlEvent::TimelineChanged(change) => Self::TimelineChanged(change),
            GraphqlEvent::Subscribed {
                subscription_id,
                feed_id,
                request_id,
                subscribed_at,
            } => Self::SubscriptionStateChanged(SubscriptionStateChanged {
                subscription_id,
                feed_id,
                state: SubscriptionState::Subscribed {
                    request_id,
                    subscribed_at,
                },
            }),
            GraphqlEvent::Unsubscribed {
                subscription_id,
                feed_id,
            } => Self::SubscriptionStateChanged(SubscriptionStateChanged {
                subscription_id,
                feed_id,
                state: SubscriptionState::Unsubscribed,
            }),
            GraphqlEvent::CrawlJobQueued { feed_url } => Self::CrawlJobQueued { feed_url },
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineChangeEvent {
    pub changed_at: Timestamp,
    pub affected_timeline_ids: Option<Vec<super::TimelineId>>,
}
