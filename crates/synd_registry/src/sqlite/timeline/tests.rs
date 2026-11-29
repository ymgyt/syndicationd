use synd_feed::types::{SubscriptionLabels, Text};

use std::sync::Arc;

use crate::{
    CreateTimelineCommand, FeedRegistry, FeedRegistryConfig, FeedRegistryError,
    SubscribeFeedCommand, UnsubscribeFeedCommand,
    event::{EventWorker, JournalWorker, TimelineCreatedEvent, Trigger},
    query::{TimelineChange, TimelineChangesQuery, TimelinesQuery},
    sqlite::test_support::*,
    timeline::{Filter, FilterExpression, Timeline},
};

#[tokio::test]
async fn subscription_catchup_reads_complete_entries_from_current_membership() -> anyhow::Result<()>
{
    let db = migrated_db().await?;
    let mut subscription = subscription("timeline-catchup");
    subscription.labels.insert("topic", "news".into());
    let registry = FeedRegistry::builder(db.clone(), FeedRegistryConfig::default()).build();
    let timeline = registry
        .create_timeline(CreateTimelineCommand {
            subscriber_id: subscription.subscriber_id.clone(),
            name: "all".into(),
            filter_expression: FilterExpression::default(),
        })
        .await?;
    let first = record_fetched_crawl(
        &db,
        &subscription.feed_url,
        rss_body_with_entry("timeline feed", "old entry", "entry-1"),
        0,
    )
    .await?;
    project_feed(&db, first).await?;
    let second = record_fetched_crawl(
        &db,
        &subscription.feed_url,
        rss_body_with_entry("timeline feed", "current entry", "entry-2"),
        1,
    )
    .await?;
    project_feed(&db, second).await?;
    store_subscription_in_db(&db, subscription.clone()).await?;
    store_subscription_in_db(
        &db,
        Subscription {
            subscriber_id: SubscriberId::new("other"),
            labels: SubscriptionLabels::default(),
            ..subscription.clone()
        },
    )
    .await?;

    let recorded = project_timeline(
        &db,
        TimelineProjInput::FeedSubscribed(feed_subscribed_event(&subscription)),
    )
    .await?;

    assert_eq!(recorded.types(), &[TimelineChangedEvent::TYPE]);
    let snapshot =
        list_timeline_entries(&db, subscription.subscriber_id, timeline.timeline_id).await?;
    assert_eq!(snapshot.nodes.len(), 1);
    let subscribed_entry = &snapshot.nodes[0].subscribed_entry;
    assert_eq!(
        subscribed_entry.entry.title().map(Text::content),
        Some("current entry")
    );
    assert_eq!(
        subscribed_entry.feed_meta.title().map(Text::content),
        Some("timeline feed")
    );
    assert_eq!(subscribed_entry.subscription_labels, subscription.labels);
    Ok(())
}

async fn crawl_archive(db: &SqliteFeedRegistryDb, url: &FeedUrl) -> anyhow::Result<()> {
    for (seq, title) in [(0, "old"), (1, "current")] {
        let crawl =
            record_fetched_crawl(db, url, rss_body_with_entry("feed", title, title), seq).await?;
        project_feed(db, crawl).await?;
    }
    Ok(())
}

#[tokio::test]
async fn create_after_crawl_projects_known_entries_from_subscribed_feeds() -> anyhow::Result<()> {
    let db = migrated_db().await?;
    let registry = FeedRegistry::builder(db.clone(), FeedRegistryConfig::default()).build();
    let subscriber_id = subscriber_id();
    let url = feed_url("archive");
    registry
        .subscribe(SubscribeFeedCommand {
            subscriber_id: subscriber_id.clone(),
            feed_url: url.clone(),
            labels: SubscriptionLabels::default(),
            crawl_policy: None,
        })
        .await?;
    crawl_archive(&db, &url).await?;
    let mut worker = JournalWorker::new(
        db.clone(),
        TimelineProj::new(),
        Arc::new(TestClock(test_occurred_at())),
    );
    worker.react(Trigger::Startup).await?;
    assert_eq!(
        registry
            .list_timelines(TimelinesQuery {
                subscriber_id: subscriber_id.clone()
            })
            .await?,
        []
    );

    let first_timeline = registry
        .create_timeline(CreateTimelineCommand {
            subscriber_id: subscriber_id.clone(),
            name: "first".into(),
            filter_expression: FilterExpression::default(),
        })
        .await?
        .timeline_id;
    worker.react(Trigger::Wake).await?;
    let first_snapshot = list_timeline_entries(&db, subscriber_id.clone(), first_timeline).await?;
    assert_eq!(first_snapshot.nodes.len(), 2);

    let timeline_id = registry
        .create_timeline(CreateTimelineCommand {
            subscriber_id: subscriber_id.clone(),
            name: "archive".into(),
            filter_expression: FilterExpression::default(),
        })
        .await?
        .timeline_id;
    let timelines_query = TimelinesQuery {
        subscriber_id: subscriber_id.clone(),
    };
    let before = registry.list_timelines(timelines_query.clone()).await?;
    assert_eq!(
        before
            .iter()
            .map(|t| (t.id, t.last_seq))
            .collect::<Vec<_>>(),
        [(timeline_id, 0), (first_timeline, 2)]
    );
    worker.react(Trigger::Wake).await?;

    let after = registry.list_timelines(timelines_query).await?;
    assert_eq!(
        after.iter().map(|t| (t.id, t.last_seq)).collect::<Vec<_>>(),
        [(timeline_id, 2), (first_timeline, 2)]
    );
    let changes_query = TimelineChangesQuery {
        subscriber_id,
        timeline_id,
        since: before[0].last_seq,
        limit: 1,
    };
    let first = registry
        .list_timeline_changes(changes_query.clone())
        .await?;
    assert!(first.has_more);
    let second = registry
        .list_timeline_changes(TimelineChangesQuery {
            since: first.seq,
            ..changes_query.clone()
        })
        .await?;
    assert!(!second.has_more);
    let mut titles = Vec::new();
    for page in [&first, &second] {
        let [TimelineChange::Upsert(node)] = page.changes.as_slice() else {
            anyhow::bail!("expected one entry on each page");
        };
        titles.push(node.subscribed_entry.entry.title().unwrap().content());
    }
    titles.sort_unstable();
    assert_eq!(titles, ["current", "old"]);
    let other = SubscriberId::new("other");
    let other_snapshot = list_timeline_entries(&db, other.clone(), timeline_id).await?;
    assert!(other_snapshot.nodes.is_empty());
    let other_changes = registry
        .list_timeline_changes(TimelineChangesQuery {
            subscriber_id: other,
            ..changes_query
        })
        .await?;
    assert!(other_changes.changes.is_empty());
    assert_eq!(other_changes.seq, 0);
    Ok(())
}

#[tokio::test]
async fn paging_entries_with_the_same_order_time_orders_by_entry_id() -> anyhow::Result<()> {
    let db = migrated_db().await?;
    let subscription = subscription("paging");
    store_subscription_in_db(&db, subscription.clone()).await?;
    crawl_archive(&db, &subscription.feed_url).await?;
    let registry = FeedRegistry::builder(db.clone(), FeedRegistryConfig::default()).build();
    let timeline = registry
        .create_timeline(CreateTimelineCommand {
            subscriber_id: subscription.subscriber_id.clone(),
            name: "all".into(),
            filter_expression: FilterExpression::default(),
        })
        .await?;
    JournalWorker::new(
        db,
        TimelineProj::new(),
        Arc::new(TestClock(test_occurred_at())),
    )
    .react(Trigger::Startup)
    .await?;

    let mut query = TimelineEntriesQuery {
        subscriber_id: subscription.subscriber_id,
        timeline_id: timeline.timeline_id,
        first: 1,
        since: Some(test_occurred_at()),
        until: None,
        after: None,
    };
    let first = registry.list_timeline_entries(query.clone()).await?;
    assert_eq!(first.nodes.len(), 1);
    assert!(first.has_next_page);
    query.after = first.end_cursor;
    let second = registry.list_timeline_entries(query.clone()).await?;
    assert_eq!(second.nodes.len(), 1);
    assert!(!second.has_next_page);
    let first_key = &first.nodes[0].cursor;
    let second_key = &second.nodes[0].cursor;
    assert_eq!(first_key.order_time(), second_key.order_time());
    assert!(first_key.entry_id() > second_key.entry_id());

    query.after = second.end_cursor;
    let empty = registry.list_timeline_entries(query).await?;
    assert!(empty.nodes.is_empty());
    assert!(empty.end_cursor.is_none());
    assert!(!empty.has_next_page);
    Ok(())
}

#[tokio::test]
async fn unsubscribe_reports_only_affected_timelines_and_pages_their_removals() -> anyhow::Result<()>
{
    let db = migrated_db().await?;
    let sub = subscription("removals");
    store_subscription_in_db(&db, sub.clone()).await?;
    crawl_archive(&db, &sub.feed_url).await?;
    let registry = FeedRegistry::builder(db.clone(), FeedRegistryConfig::default()).build();
    for (name, filter) in [("a", "true"), ("b", "true"), ("empty", "false")] {
        registry
            .create_timeline(CreateTimelineCommand {
                subscriber_id: sub.subscriber_id.clone(),
                name: name.into(),
                filter_expression: FilterExpression::new(filter),
            })
            .await?;
    }
    JournalWorker::new(
        db.clone(),
        TimelineProj::new(),
        Arc::new(TestClock(test_occurred_at())),
    )
    .react(Trigger::Startup)
    .await?;
    let timelines = registry
        .list_timelines(TimelinesQuery {
            subscriber_id: sub.subscriber_id.clone(),
        })
        .await?;
    registry
        .unsubscribe(UnsubscribeFeedCommand {
            subscriber_id: sub.subscriber_id.clone(),
            feed_url: sub.feed_url.clone(),
        })
        .await?;
    let mut tx = db.begin().await?;
    let events = <TimelineProj as Projector<SqliteFeedRegistryDb>>::project(
        &mut TimelineProj::new(),
        &mut tx,
        TimelineProjInput::FeedUnsubscribed(FeedUnsubscribedEvent::new(SubscriptionKey::new(
            sub.subscriber_id.clone(),
            sub.feed_url,
        ))),
    )
    .await?;
    tx.commit().await?;
    let [Event::TimelineChanged(event)] = events.as_slice() else {
        anyhow::bail!("expected one timeline notification")
    };
    assert_eq!(event.affected_timeline_ids.len(), 2);
    for timeline in &timelines[..2] {
        assert!(event.affected_timeline_ids.contains(&timeline.id));
        let query = TimelineChangesQuery {
            subscriber_id: sub.subscriber_id.clone(),
            timeline_id: timeline.id,
            since: timeline.last_seq,
            limit: 1,
        };
        let first = registry.list_timeline_changes(query.clone()).await?;
        let last = registry
            .list_timeline_changes(TimelineChangesQuery {
                since: first.seq,
                ..query
            })
            .await?;
        assert!(first.has_more);
        assert!(!last.has_more);
        assert_eq!(last.seq, timeline.last_seq + 2);
        assert!(
            matches!((first.changes.as_slice(), last.changes.as_slice()),
            ([TimelineChange::Remove { entry_id: a }], [TimelineChange::Remove { entry_id: b }]) if a != b)
        );
    }
    Ok(())
}

#[tokio::test]
async fn competing_creates_record_one_event_for_the_same_subscriber_and_name() -> anyhow::Result<()>
{
    let db = migrated_db().await?;
    let registry = FeedRegistry::builder(db.clone(), FeedRegistryConfig::default()).build();
    let command = CreateTimelineCommand {
        subscriber_id: subscriber_id(),
        name: "all".into(),
        filter_expression: FilterExpression::default(),
    };
    let results = tokio::join!(
        registry.create_timeline(command.clone()),
        registry.create_timeline(command.clone())
    );
    let created = match results {
        (Ok(created), Err(FeedRegistryError::TimelineNameAlreadyExists { name }))
        | (Err(FeedRegistryError::TimelineNameAlreadyExists { name }), Ok(created))
            if name == command.name =>
        {
            created
        }
        other => anyhow::bail!("unexpected create results: {other:?}"),
    };
    let upper = registry
        .create_timeline(CreateTimelineCommand {
            name: "All".into(),
            ..command.clone()
        })
        .await?;
    registry
        .create_timeline(CreateTimelineCommand {
            subscriber_id: SubscriberId::new("other"),
            ..command.clone()
        })
        .await?;

    assert_eq!(
        registry
            .list_timelines(TimelinesQuery {
                subscriber_id: command.subscriber_id.clone()
            })
            .await?,
        [
            Timeline {
                id: upper.timeline_id,
                name: "All".into(),
                last_seq: 0,
                filter: Filter::default(),
            },
            Timeline {
                id: created.timeline_id,
                name: "all".into(),
                last_seq: 0,
                filter: Filter::default(),
            },
        ]
    );
    let mut tx = db.begin().await?;
    let batch = tx
        .read_after(
            &EventCursor::initial(ProcessorId::TimelineProjection),
            EventInterests::new([TimelineCreatedEvent::TYPE]),
        )
        .await?;
    assert_eq!(batch.events().len(), 3);
    assert_eq!(
        batch.events()[0].event(),
        &Event::TimelineCreated(TimelineCreatedEvent {
            timeline_id: created.timeline_id,
            subscriber_id: command.subscriber_id,
            name: command.name,
            filter: Filter::default(),
        })
    );
    Ok(())
}
