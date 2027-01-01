use client::{
    Event,
    payload::{CreateTimelineInput, ListTimelineEntriesInput, SubscribeInput, TimelineEntryChange},
};
use domain::labels::Labels;

use super::support::{RunningTestCase, TestCase};

#[tokio::test]
async fn subscribed_article_appears_in_timeline_and_changes() {
    let scenario = async |case: &RunningTestCase| {
        let client = case.client();
        let timeline = client
            .create_timeline(CreateTimelineInput {
                name: "Reading".into(),
                filter_expression: "true".into(),
            })
            .await
            .unwrap()
            .timeline_id;

        let mut events = client.watch_feed_events().await.unwrap();
        assert!(matches!(
            events.next_event().await.unwrap(),
            Event::EventsReady
        ));
        client
            .subscribe(SubscribeInput {
                url: case.feed_url("rust"),
                labels: Labels::default(),
                crawl_policy: None,
            })
            .await
            .unwrap();

        loop {
            if let Event::TimelineEntryChanged(change) = events.next_event().await.unwrap() {
                assert_eq!(
                    change.affected_timeline_ids.as_deref(),
                    Some([timeline].as_slice())
                );
                break;
            }
        }

        let request = ListTimelineEntriesInput::builder()
            .timeline_id(timeline)
            .build();
        let page = client.list_timeline_entries(request).await.unwrap();
        let [payload] = page.nodes.as_slice() else {
            panic!(
                "expected one article after TimelineEntryChanged, got {:?}",
                page.nodes
            );
        };
        assert_eq!(payload.entry.title().unwrap().as_str(), "Rust news");

        let changes = client
            .list_timeline_entry_changes(timeline, 0, 1)
            .await
            .unwrap();
        let [TimelineEntryChange::Upsert { entry: upsert }] = changes.changes.as_slice() else {
            panic!("expected one upsert, got {:?}", changes.changes);
        };
        assert_eq!(upsert.entry, payload.entry);
    };

    TestCase::default()
        .with_feed("rust", include_str!("feeds/rust.xml"))
        .run(scenario)
        .await;
}
