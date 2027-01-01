use client::{
    Event, SubscriptionLabels,
    payload::{CreateTimelineInput, SubscribeFeedInput, TimelineChange, TimelineEntriesRequest},
};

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
            .subscribe_feed(SubscribeFeedInput {
                url: case.feed_url("rust"),
                labels: SubscriptionLabels::default(),
                crawl_policy: None,
            })
            .await
            .unwrap();

        loop {
            if let Event::TimelineChanged(change) = events.next_event().await.unwrap() {
                assert_eq!(
                    change.affected_timeline_ids.as_deref(),
                    Some([timeline].as_slice())
                );
                break;
            }
        }

        let request = TimelineEntriesRequest::builder()
            .timeline_id(timeline)
            .build();
        let page = client.fetch_timeline_entries(request).await.unwrap();
        let [entry] = page.nodes.as_slice() else {
            panic!(
                "expected one article after TimelineChanged, got {:?}",
                page.nodes
            );
        };
        assert_eq!(entry.article.title().unwrap().as_str(), "Rust news");

        let changes = client.fetch_timeline_changes(timeline, 0, 1).await.unwrap();
        let [TimelineChange::Upsert { entry: upsert }] = changes.changes.as_slice() else {
            panic!("expected one upsert, got {:?}", changes.changes);
        };
        assert_eq!(upsert.article, entry.article);
    };

    TestCase::default()
        .with_feed("rust", include_str!("feeds/rust.xml"))
        .run(scenario)
        .await;
}
