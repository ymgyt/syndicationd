use synd_feed::types::{FeedType, Link, Text};

use crate::sqlite::test_support::*;

#[tokio::test]
async fn article_urls_are_cleaned_after_identification_and_before_deduplication()
-> anyhow::Result<()> {
    let url = feed_url("article-urls");
    let body = br#"<rss version="2.0"><channel><title>News</title>
        <item><link>https://example.com/post?id=42&amp;utm_source=a#comments</link></item>
        <item><link>https://example.com/post?id=42&amp;utm_source=b#comments</link></item>
        <item><guid>stable</guid><link>https://example.com/post?utm_source=a</link></item>
        <item><guid>stable</guid><link>https://example.com/post?utm_source=b</link></item>
    </channel></rss>"#;
    let db = migrated_db().await?;
    let crawl = record_fetched_crawl(&db, &url, body.to_vec(), 0).await?;
    project_feed(&db, crawl).await?;

    let pages = db.list_feed_entries(std::slice::from_ref(&url), 10).await?;
    let mut articles: Vec<_> = pages[&url]
        .entries
        .iter()
        .map(|entry| entry.website_url(FeedType::RSS2).unwrap())
        .collect();
    articles.sort_unstable();
    assert_eq!(
        articles,
        [
            "https://example.com/post",
            "https://example.com/post?id=42#comments",
            "https://example.com/post?id=42#comments",
        ]
    );
    Ok(())
}

#[tokio::test]
async fn removes_utm_parameters_from_each_unsigned_entry_link() -> anyhow::Result<()> {
    let url = feed_url("entry-links");
    let body = br#"<feed xmlns="http://www.w3.org/2005/Atom"><title>News</title>
        <link rel="alternate" href="https://example.com/?utm_source=feed"/>
        <entry><id>urn:example:1</id><title>Post</title>
            <link rel="alternate" href="https://example.com/post?utm_source=rss"/>
            <link rel="related" href="https://example.com/related?utm_source=rss&amp;id=2"/>
            <link rel="related" href="https://example.com/file?utm_source=rss&amp;X-Amz-Signature=abc"/>
        </entry></feed>"#;
    let db = migrated_db().await?;
    let crawl = record_fetched_crawl(&db, &url, body.to_vec(), 0).await?;
    project_feed(&db, crawl).await?;

    let urls = std::slice::from_ref(&url);
    let metadata = db.list_feed_metadata(urls).await?;
    assert_eq!(
        metadata[&url].website_url(),
        Some("https://example.com/?utm_source=feed")
    );
    let pages = db.list_feed_entries(urls, 1).await?;
    let entry = &pages[&url].entries[0];
    let hrefs: Vec<_> = entry.links().iter().map(Link::href).collect();
    assert_eq!(
        hrefs,
        [
            "https://example.com/post",
            "https://example.com/related?id=2",
            "https://example.com/file?utm_source=rss&X-Amz-Signature=abc",
        ]
    );
    Ok(())
}

fn rss_with_category(category_element: &str) -> Vec<u8> {
    format!(
        "<rss version='2.0'><channel><title>News</title><item><guid>news</guid>\
         <title>New Regions</title>{category_element}</item></channel></rss>"
    )
    .into_bytes()
}

#[tokio::test]
async fn rss_category_terms_round_trip_and_only_set_changes_emit_events() -> anyhow::Result<()> {
    use crate::event::EntryChangedEvent;

    let url = feed_url("news");
    let db = migrated_db().await?;

    let observations = [
        (
            "auth,topic:systems/kernel",
            vec![EntryDiscoveredEvent::TYPE],
            vec!["auth", "topic:systems/kernel"],
        ),
        (
            "topic:systems/kernel, auth,, auth",
            vec![],
            vec!["auth", "topic:systems/kernel"],
        ),
        (
            "topic:systems/kernel",
            vec![EntryChangedEvent::TYPE],
            vec!["topic:systems/kernel"],
        ),
        ("", vec![EntryChangedEvent::TYPE], vec![]),
    ];
    for (seq, (category, events, terms)) in (0..).zip(observations) {
        let body = rss_with_category(&format!("<category>{category}</category>"));
        let crawl = record_fetched_crawl(&db, &url, body, seq).await?;
        assert_eq!(project_feed(&db, crawl).await?.types(), events);
        let pages = db.list_feed_entries(std::slice::from_ref(&url), 1).await?;
        let entry = &pages[&url].entries[0];
        let categories = entry.source_categories()?;
        assert_eq!(categories.is_none(), terms.is_empty());
        let stored: Vec<_> = categories
            .into_iter()
            .flatten()
            .map(|category| category.term)
            .collect();
        assert_eq!(stored, terms);
    }
    Ok(())
}

#[tokio::test]
async fn only_rss_category_terms_are_comma_delimited() -> anyhow::Result<()> {
    let url = feed_url("categories");
    let db = migrated_db().await?;
    let rss = rss_with_category("<category domain='topics'>a,b</category>");
    let atom = br#"<feed xmlns="http://www.w3.org/2005/Atom">
        <title>News</title><entry><id>news</id><title>New Regions</title>
        <category term="a,b" scheme="topics" label="A and B"/></entry></feed>"#;
    let cases = [
        (
            rss,
            serde_json::json!([{"term":"a","scheme":"topics"}, {"term":"b","scheme":"topics"}]),
        ),
        (
            atom.to_vec(),
            serde_json::json!([{"term":"a,b","scheme":"topics","label":"A and B"}]),
        ),
    ];
    for (seq, (body, expected)) in (0..).zip(cases) {
        let crawl = record_fetched_crawl(&db, &url, body, seq).await?;
        project_feed(&db, crawl).await?;
        let pages = db.list_feed_entries(std::slice::from_ref(&url), 1).await?;
        let entry = &pages[&url].entries[0];
        assert_eq!(entry.labels()["source.categories"], expected);
    }
    Ok(())
}

#[tokio::test]
async fn feed_projection_stores_a_complete_current_feed() -> anyhow::Result<()> {
    let db = migrated_db().await?;
    let feed_url = feed_url("feed-projection");
    let crawl = record_fetched_crawl(
        &db,
        &feed_url,
        rss_body_with_entry("feed title", "entry title", "entry-1"),
        0,
    )
    .await?;

    let recorded = project_feed(&db, crawl).await?;

    assert_eq!(recorded.types(), &[EntryDiscoveredEvent::TYPE]);
    let urls = std::slice::from_ref(&feed_url);
    let metadata = db.list_feed_metadata(urls).await?;
    let pages = db.list_feed_entries(urls, 1).await?;
    assert_eq!(
        metadata[&feed_url].title().map(Text::content),
        Some("feed title")
    );
    assert_eq!(
        pages[&feed_url].entries[0].title().map(Text::content),
        Some("entry title")
    );
    Ok(())
}

#[tokio::test]
async fn feed_projection_replaces_membership_without_deleting_catalog_history() -> anyhow::Result<()>
{
    let db = migrated_db().await?;
    let feed_url = feed_url("feed-membership");
    let first = record_fetched_crawl(
        &db,
        &feed_url,
        rss_body_with_entry("feed", "old entry", "entry-1"),
        0,
    )
    .await?;
    project_feed(&db, first).await?;
    let second = record_fetched_crawl(
        &db,
        &feed_url,
        rss_body_with_entry("feed", "current entry", "entry-2"),
        1,
    )
    .await?;

    project_feed(&db, second).await?;

    let pages = db
        .list_feed_entries(std::slice::from_ref(&feed_url), 10)
        .await?;
    let catalog_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM entry")
        .fetch_one(&db.pool)
        .await?;
    let titles = pages[&feed_url]
        .entries
        .iter()
        .filter_map(|entry| entry.title().map(Text::content))
        .collect::<Vec<_>>();
    assert_eq!(titles, ["current entry"]);
    assert_eq!(catalog_count, 2);
    Ok(())
}

fn rss_with_items(items: &[(&str, &str)]) -> Vec<u8> {
    use std::fmt::Write;
    let mut body = String::from(
        r#"<rss version="2.0"><channel><title>feed</title><link>https://example.com/</link><description>feed</description>"#,
    );
    for (id, title) in items {
        write!(body, "<item><guid>{id}</guid><title>{title}</title></item>").unwrap();
    }
    body.push_str("</channel></rss>");
    body.into_bytes()
}

#[tokio::test]
async fn list_feed_metadata_returns_only_requested_snapshots_without_reading_entries()
-> anyhow::Result<()> {
    use crate::{FeedRegistry, FeedRegistryConfig};

    let db = migrated_db().await?;
    let news = feed_url("news");
    let empty = feed_url("empty");
    let pending = subscription("pending");
    store_subscription_in_db(&db, pending.clone()).await?;
    for (url, body) in [
        (news.clone(), rss_body_with_entry("News", "Post", "post")),
        (empty.clone(), rss_with_items(&[])),
        (feed_url("unrequested"), rss_with_items(&[])),
    ] {
        let crawl = record_fetched_crawl(&db, &url, body, 0).await?;
        project_feed(&db, crawl).await?;
    }
    // Metadata must remain readable even if an entry document cannot be decoded.
    sqlx::query("UPDATE entry SET entry_json = '{}'")
        .execute(&db.pool)
        .await?;
    let registry = FeedRegistry::builder(db, FeedRegistryConfig::default()).build();
    let mut urls = vec![news.clone(); 1_000];
    urls.extend([empty.clone(), pending.feed_url, feed_url("unknown")]);
    let metadata = registry.list_feed_metadata(&urls).await?;
    assert_eq!(metadata.len(), 2);
    assert_eq!(metadata[&news].title().map(Text::content), Some("News"));
    assert!(metadata.contains_key(&empty));
    assert!(registry.list_feed_metadata(&[]).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn list_feed_entries_limits_each_feed_in_display_order() -> anyhow::Result<()> {
    use crate::{FeedRegistry, FeedRegistryConfig};

    let db = migrated_db().await?;
    let news = feed_url("news");
    let other = feed_url("other");
    let empty = feed_url("empty");
    let unknown = feed_url("unknown");
    let news_body = br#"<rss version="2.0"><channel><title>News</title>
        <item><guid>old</guid><pubDate>Tue, 02 Jun 2026 12:00:00 GMT</pubDate></item>
        <item><guid>one</guid><pubDate>Wed, 03 Jun 2026 12:00:00 GMT</pubDate></item>
        <item><guid>two</guid><pubDate>Wed, 03 Jun 2026 12:00:00 GMT</pubDate></item>
        </channel></rss>"#;
    for (url, body) in [
        (news.clone(), news_body.to_vec()),
        (empty.clone(), rss_with_items(&[])),
        (
            other.clone(),
            rss_with_items(&[("other", "Other"), ("another", "Another")]),
        ),
    ] {
        let crawl = record_fetched_crawl(&db, &url, body, 0).await?;
        project_feed(&db, crawl).await?;
    }

    // Entry pages have no dependency on the feed's metadata document.
    sqlx::query("UPDATE feed_snapshot SET meta_json = '{}'")
        .execute(&db.pool)
        .await?;
    let registry = FeedRegistry::builder(db, FeedRegistryConfig::default()).build();
    let urls = [
        other.clone(),
        news.clone(),
        unknown.clone(),
        empty.clone(),
        news.clone(),
    ];
    let pages = registry.list_feed_entries(&urls, 2).await?;
    assert_eq!(pages.len(), 4);
    let entries = &pages[&news].entries;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].published(), entries[1].published());
    assert!(entries[0].id() > entries[1].id());
    assert!(pages[&news].has_next_page);
    assert_eq!(pages[&other].entries.len(), 2);
    assert!(!pages[&other].has_next_page);
    for url in [&empty, &unknown] {
        assert_eq!(pages[url].entries, []);
        assert!(!pages[url].has_next_page);
    }
    let zero = registry
        .list_feed_entries(&[news.clone(), empty.clone()], 0)
        .await?;
    assert_eq!(zero[&news].entries, []);
    assert!(zero[&news].has_next_page);
    assert!(!zero[&empty].has_next_page);
    assert!(registry.list_feed_entries(&[], 2).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn conflicting_ids_preserve_only_existing_membership_while_valid_entries_are_applied()
-> anyhow::Result<()> {
    use crate::event::EntryChangedEvent;
    let db = migrated_db().await?;
    let url = feed_url("partial-conflict");
    let initial = rss_with_items(&[("b", "keep"), ("d", "old"), ("e", "expired")]);
    project_feed(&db, record_fetched_crawl(&db, &url, initial, 0).await?).await?;
    let mixed = rss_with_items(&[
        ("b", "conflict one"),
        ("b", "conflict two"),
        ("b", "conflict one"),
        ("x", "new conflict one"),
        ("x", "new conflict two"),
        ("d", "updated"),
        ("c", "new"),
        ("c", "new"),
    ]);
    let event = record_fetched_crawl(&db, &url, mixed, 1).await?;
    let recorded = project_feed(&db, event.clone()).await?;
    assert_eq!(
        recorded.types(),
        &[EntryChangedEvent::TYPE, EntryDiscoveredEvent::TYPE]
    );
    assert_eq!(project_feed(&db, event).await?.types(), []);

    let pages = db.list_feed_entries(std::slice::from_ref(&url), 10).await?;
    let mut titles: Vec<_> = pages[&url]
        .entries
        .iter()
        .map(|entry| entry.title().unwrap().content())
        .collect();
    titles.sort_unstable();
    assert_eq!(titles, ["keep", "new", "updated"]);

    // A later unambiguous observation can update the previously skipped entry.
    let recovered = rss_with_items(&[("b", "resolved")]);
    let recorded = project_feed(&db, record_fetched_crawl(&db, &url, recovered, 2).await?).await?;
    assert_eq!(recorded.types(), &[EntryChangedEvent::TYPE]);
    Ok(())
}
