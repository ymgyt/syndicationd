use serde::Deserialize;
use synd_feed::types::{FeedUrl, Time};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
pub enum FeedEvent {
    FeedEventsReady,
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
    #[serde(rename = "SubscriptionRequested")]
    Requested {
        requested_at: Time,
    },
    Subscribed {
        subscribed_at: Time,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineChangeEvent {
    pub changed_at: Time,
    pub affected_feeds: Option<Vec<FeedUrl>>,
    pub affected_timeline_ids: Option<Vec<super::TimelineId>>,
}

#[cfg(test)]
mod tests {
    use core::assert_matches;

    use super::FeedEvent;

    #[test]
    fn decodes_timeline_changed_feed_event() {
        let event: FeedEvent = serde_json::from_value(serde_json::json!({
            "__typename": "TimelineChanged",
            "changedAt": "2026-06-13T00:00:00Z",
            "affectedFeeds": ["https://example.com/feed.xml"],
            "affectedTimelineIds": ["00000000-0000-0000-0000-000000000001"]
        }))
        .unwrap();

        let FeedEvent::TimelineChanged(event) = event else {
            panic!("expected a timeline change")
        };
        assert_eq!(event.changed_at.to_rfc3339(), "2026-06-13T00:00:00+00:00");
        assert_eq!(
            event.affected_timeline_ids.unwrap(),
            [super::super::TimelineId::from_u128(1)]
        );
        assert_matches!(event.affected_feeds, Some(feeds) if feeds.len() == 1);
    }
}
