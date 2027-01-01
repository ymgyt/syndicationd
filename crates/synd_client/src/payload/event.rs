use serde::Deserialize;
use synd_domain::{
    FeedId, SubscriptionId,
    event::{SubscriptionState, SubscriptionStateChanged},
    feed::FeedUrl,
    subscription::SubscriptionRequestId,
};
use synd_feed::types::Time;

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
        subscribed_at: Time,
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
    pub changed_at: Time,
    pub affected_timeline_ids: Option<Vec<super::TimelineId>>,
}

#[cfg(test)]
mod tests {
    use super::Event;

    #[test]
    fn decodes_events_ready() {
        let event = serde_json::from_str::<Event>(r#"{"__typename":"EventsReady"}"#).unwrap();
        assert!(matches!(event, Event::EventsReady));
    }

    #[test]
    fn decodes_timeline_changed_feed_event() {
        let event: Event = serde_json::from_value(serde_json::json!({
            "__typename": "TimelineChanged",
            "changedAt": "2026-06-13T00:00:00Z",
            "affectedTimelineIds": ["00000000-0000-0000-0000-000000000001"]
        }))
        .unwrap();

        let Event::TimelineChanged(event) = event else {
            panic!("expected a timeline change")
        };
        assert_eq!(event.changed_at.to_string(), "2026-06-13T00:00:00Z");
        assert_eq!(
            event.affected_timeline_ids.unwrap(),
            [super::super::TimelineId::from_u128(1)]
        );
    }
}
