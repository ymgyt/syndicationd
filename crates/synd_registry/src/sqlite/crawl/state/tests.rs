use synd_feed::feed::service::{FeedConditionalFetch, FeedParseErrorKind};

use crate::crawl::state::{
    CrawlHealth, CrawlStateError, FailureStreak, LastCrawlResult, UpsertCrawlStateCommand,
};

use crate::sqlite::test_support::*;

#[tokio::test]
async fn list_last_crawl_results_returns_only_completed_requested_feeds() -> anyhow::Result<()> {
    use std::collections::HashMap;

    use crate::{FeedRegistry, FeedRegistryConfig, crawl::state::CrawlHttpErrorKind};

    let db = migrated_db().await?;
    let news = feed_url("news");
    let missing = feed_url("missing");
    let pending = feed_url("pending");
    let other = feed_url("other");
    let start = test_occurred_at();
    let end = start + chrono::Duration::seconds(1);
    let failed = LastCrawlResult::abnormal(
        start,
        end,
        Some(FeedHttpStatus::new(404)),
        CrawlStateError::http(CrawlHttpErrorKind::NotFound),
        None,
    );
    let later = end + chrono::Duration::hours(1);
    let success = LastCrawlResult::normal(
        later,
        later + chrono::Duration::seconds(1),
        Some(FeedHttpStatus::new(304)),
        None,
    );
    let mut tx = db.begin().await?;
    for url in [&news, &missing, &pending, &other] {
        store_feed(&mut tx, url).await?;
    }
    for (url, last) in [
        (&news, &failed),
        (&news, &success),
        (&missing, &failed),
        (&other, &success),
    ] {
        tx.upsert_crawl_state(UpsertCrawlStateCommand::new(
            url.clone(),
            last.clone(),
            CrawlHealth::for_last_result(last, None),
            FeedConditionalFetch::default(),
        ))
        .await?;
    }
    tx.commit().await?;

    let registry = FeedRegistry::builder(db, FeedRegistryConfig::default()).build();
    let mut urls = vec![news.clone(); 1_000];
    urls.extend([missing.clone(), pending, feed_url("unknown")]);
    assert_eq!(
        registry.list_last_crawl_results(&urls).await?,
        HashMap::from([(news, success), (missing, failed)]),
    );
    assert!(registry.list_last_crawl_results(&[]).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn crawl_state_round_trips_and_joins_into_due_input() -> anyhow::Result<()> {
    let db = migrated_db().await?;
    let subscription = subscription("crawl-state");
    let started_at = DateTime::UNIX_EPOCH - chrono::Duration::nanoseconds(1);
    let finished_at = started_at + chrono::Duration::minutes(1);

    let mut tx = db.begin().await?;
    store_subscription(&mut tx, subscription.clone()).await?;
    tx.commit().await?;
    project_crawl_targets(
        &db,
        vec![SubEvent::Subscribed(feed_subscribed_event(&subscription))],
    )
    .await?;
    assert_eq!(db.load_crawl_state(&subscription.feed_url).await?, None);

    let command = UpsertCrawlStateCommand::new(
        subscription.feed_url.clone(),
        LastCrawlResult::abnormal(
            started_at,
            finished_at,
            Some(FeedHttpStatus::new(200)),
            CrawlStateError::parse(FeedParseErrorKind::InvalidFeed),
            Some(finished_at + chrono::Duration::hours(1)),
        ),
        CrawlHealth {
            failure_streak: FailureStreak::new(2),
        },
        FeedConditionalFetch {
            etag: Some("etag-value".to_owned()),
            last_modified: Some("last-modified-value".to_owned()),
        },
    );
    let mut tx = db.begin().await?;
    let input = tx
        .load_crawl_due_input(&subscription.feed_url)
        .await?
        .expect("active target should have a due input before its first crawl");
    assert_eq!(input.state, None);
    tx.upsert_crawl_state(command.clone()).await?;

    let input = tx
        .load_crawl_due_input(&subscription.feed_url)
        .await?
        .expect("active target should have a due input");
    tx.commit().await?;

    let state = db
        .load_crawl_state(&subscription.feed_url)
        .await?
        .expect("crawl state should be stored");
    assert_eq!(state.feed_url, command.feed_url);
    assert_eq!(state.last, command.last);
    assert_eq!(state.health, command.health);
    assert_eq!(state.conditional, command.conditional);
    assert_eq!(input.state.as_ref(), Some(&state));
    let last = db
        .list_last_crawl_results(std::slice::from_ref(&subscription.feed_url))
        .await?;
    assert_eq!(last.get(&subscription.feed_url), Some(&command.last));
    assert_eq!(db.load_crawl_state(&feed_url("other")).await?, None);
    Ok(())
}
