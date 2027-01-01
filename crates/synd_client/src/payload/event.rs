use serde::Deserialize;
use synd_domain::{feed::FeedUrl, subscription::SubscriptionId};
use synd_feed::types::Time;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
pub enum FeedEvent {
    EventsReady,
    TimelineChanged(TimelineChangeEvent),
    SubscriptionStateChanged {
        feed_url: FeedUrl,
        state: SubscriptionState,
    },
    CrawlJobQueued {
        feed_url: FeedUrl,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
pub enum SubscriptionState {
    Subscribed {
        subscription_id: SubscriptionId,
        subscribed_at: Time,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineChangeEvent {
    pub changed_at: Time,
    pub affected_timeline_ids: Option<Vec<super::TimelineId>>,
}

#[cfg(test)]
mod tests {
    use super::FeedEvent;

    #[test]
    fn decodes_events_ready() {
        let event = serde_json::from_str::<FeedEvent>(r#"{"__typename":"EventsReady"}"#).unwrap();
        assert!(matches!(event, FeedEvent::EventsReady));
    }

    #[test]
    fn decodes_timeline_changed_feed_event() {
        let event: FeedEvent = serde_json::from_value(serde_json::json!({
            "__typename": "TimelineChanged",
            "changedAt": "2026-06-13T00:00:00Z",
            "affectedTimelineIds": ["00000000-0000-0000-0000-000000000001"]
        }))
        .unwrap();

        let FeedEvent::TimelineChanged(event) = event else {
            panic!("expected a timeline change")
        };
        assert_eq!(event.changed_at.to_string(), "2026-06-13T00:00:00Z");
        assert_eq!(
            event.affected_timeline_ids.unwrap(),
            [super::super::TimelineId::from_u128(1)]
        );
    }
}
