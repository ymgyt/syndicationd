use rusqlite::Connection;
use sha2::{Digest, Sha384};

use super::{MigrationError, MigrationState};

// SQLx recorded the SHA-384 digest of each migration's exact SQL text.
const LEGACY_MIGRATIONS: [(i64, &str); 5] = [
    (1, include_str!("../../../db/legacy/0001_feed.sql")),
    (2, include_str!("../../../db/legacy/0002_crawl.sql")),
    (3, include_str!("../../../db/legacy/0003_content.sql")),
    (4, include_str!("../../../db/legacy/0004_timeline.sql")),
    (5, include_str!("../../../db/legacy/0005_event.sql")),
];

impl MigrationState {
    /// Only v0.4.0's five migrations and a single subscriber are supported.
    pub(super) fn detect_legacy(db: &Connection) -> Result<Self, MigrationError> {
        let mut statement =
            db.prepare("SELECT version, success, checksum FROM _sqlx_migrations ORDER BY version")?;
        let mut rows = statement.query([])?;
        for (version, sql) in LEGACY_MIGRATIONS {
            let row = rows.next()?.ok_or(MigrationError::UnsupportedSqlx)?;
            if row.get::<_, i64>(0)? != version
                || row.get::<_, i64>(1)? != 1
                || row.get::<_, Vec<u8>>(2)? != Sha384::digest(sql).as_slice()
            {
                return Err(MigrationError::UnsupportedSqlx);
            }
        }
        if rows.next()?.is_some() {
            return Err(MigrationError::UnsupportedSqlx);
        }

        // An empty timeline can outlive its subscriber's last subscription.
        let subscribers: i64 = db.query_row(
            "SELECT count(*) FROM (
                SELECT subscriber_id FROM timeline
                UNION SELECT subscriber_id FROM feed_subscription
                LIMIT 2
            )",
            [],
            |row| row.get(0),
        )?;
        if subscribers > 1 {
            return Err(MigrationError::MultipleSubscribers);
        }
        Ok(Self::V0_4_0)
    }
}

pub(super) mod import {
    use std::{collections::HashMap, fmt::Write as _};

    use feed_rs::parser::Builder;
    use jiff::Timestamp;
    use rusqlite::{Connection, OptionalExtension as _, params};
    use serde::{Deserialize, Serialize};
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use tracing::warn;
    use uuid::Uuid;
    use zstd::stream::read::Decoder;

    use super::MigrationError;

    /// Imports v0.4.0 rows into a separate database at schema 0001.
    pub(in crate::sqlite::migration) struct Import<'a> {
        source: rusqlite::Transaction<'a>,
        target: rusqlite::Transaction<'a>,
    }

    impl<'a> Import<'a> {
        pub(in crate::sqlite::migration) fn run(
            source: &'a mut Connection,
            target: &'a mut Connection,
        ) -> Result<(), MigrationError> {
            let import = Self {
                source: source.transaction()?,
                target: target.transaction()?,
            };
            import.copy_rows()?;
            import.target.commit()?;
            Ok(())
        }

        fn copy_rows(&self) -> Result<(), MigrationError> {
            let feeds = self.feeds()?;
            self.subscriptions(&feeds)?;
            self.crawl_targets(&feeds)?;
            self.crawl_states()?;
            let timeline = self.timeline()?;
            self.entries(&feeds, timeline)
        }

        fn timeline(&self) -> Result<Option<Uuid>, MigrationError> {
            let Some(seq) = self
                .source
                .query_row("SELECT last_seq FROM timeline", [], |row| {
                    row.get::<_, i64>(0)
                })
                .optional()?
            else {
                return Ok(None);
            };
            let id = Uuid::now_v7();
            self.target.execute(
                "INSERT INTO timeline (timeline_id, name, last_seq) VALUES (?, 'all', ?)",
                params![id.as_bytes(), seq],
            )?;
            Ok(Some(id))
        }

        // The snapshot is the only place v0.4.0 retained the publisher's IDs.
        // Never match by position or URL: both can change between observations.
        fn original_ids(&self) -> Result<HashMap<String, String>, MigrationError> {
            let mut snapshots = self.source.prepare(
                "SELECT f.pk, f.url, b.bytes FROM feed_snapshot s
                 JOIN feed f ON f.pk = s.feed_pk
                 JOIN blob b ON b.pk = s.body_blob_pk
                 WHERE b.compression_algo = 'zstd'",
            )?;
            let mut ids = HashMap::new();
            let mut rows = snapshots.query([])?;
            while let Some(row) = rows.next()? {
                let url: String = row.get(1)?;
                let bytes: Vec<u8> = row.get(2)?;
                let parser = Builder::new()
                    .base_uri(Some(&url))
                    .id_generator(|_, _, _| String::new())
                    .build();
                let feed = match parser.parse(Decoder::new(bytes.as_slice())?) {
                    Ok(feed) => feed,
                    Err(error) => {
                        let feed_pk: i64 = row.get(0)?;
                        warn!(feed_pk, %error, "Could not recover publisher IDs from the v0.4.0 snapshot");
                        continue;
                    }
                };
                for entry in feed.entries {
                    let original = entry.id.trim();
                    if !original.is_empty() {
                        ids.insert(legacy_entry_id(&url, original), original.to_owned());
                    }
                }
            }
            Ok(ids)
        }

        fn entries(
            &self,
            feeds: &HashMap<i64, Uuid>,
            timeline: Option<Uuid>,
        ) -> Result<(), MigrationError> {
            let mut originals = self.original_ids()?;
            // A single subscriber has at most one timeline row per article.
            let mut entries = self.source.prepare(
                "SELECT e.feed_pk, e.entry_id, e.entry_json, e.order_time,
                        f.entry_id IS NOT NULL AS current, t.seq, t.deleted
                 FROM entry e
                 LEFT JOIN feed_entry f ON f.feed_pk = e.feed_pk AND f.entry_id = e.entry_id
                 LEFT JOIN timeline_entry t ON t.entry_id = e.entry_id
                 ORDER BY current DESC, e.entry_id",
            )?;
            let mut catalog = self.target.prepare(
                "INSERT INTO entry (entry_id, feed_id, entry_json, order_time)
                 VALUES (?, ?, ?, ?) ON CONFLICT(entry_id) DO NOTHING",
            )?;
            let mut membership = self
                .target
                .prepare("INSERT INTO feed_entry (feed_id, entry_id) VALUES (?, ?)")?;
            let mut item = self.target.prepare(
                "INSERT INTO timeline_entry (timeline_id, entry_id, order_time, seq, deleted)
                 VALUES (?, ?, ?, ?, ?)",
            )?;
            let mut rows = entries.query([])?;
            while let Some(row) = rows.next()? {
                let Some(&feed) = feeds.get(&row.get::<_, i64>(0)?) else {
                    continue;
                };
                let old: String = row.get(1)?;
                let mut entry: Entry = serde_json::from_str(&row.get::<_, String>(2)?)?;
                entry.original_id = originals.remove(&old);
                let order = timestamp(&row.get::<_, String>(3)?)?;
                let json = entry.inner_json();
                let mut id = entry.id(feed, &old);
                // Distinct articles can share the same fallback URL or title. Prefer the
                // current member and keep the other article under its own stable ID.
                if catalog.execute(params![id, feed.as_bytes(), json, order])? == 0 {
                    id = entry_id(feed, &old);
                    self.target.execute(
                        "INSERT INTO entry (entry_id, feed_id, entry_json, order_time) VALUES (?, ?, ?, ?)",
                        params![id, feed.as_bytes(), json, order],
                    )?;
                }
                if row.get::<_, bool>(4)? {
                    membership.execute(params![feed.as_bytes(), id])?;
                }
                if let (Some(timeline), Some(seq)) = (timeline, row.get::<_, Option<i64>>(5)?) {
                    item.execute(params![
                        timeline.as_bytes(),
                        id,
                        order,
                        seq,
                        row.get::<_, bool>(6)?
                    ])?;
                }
            }
            Ok(())
        }

        fn feeds(&self) -> Result<HashMap<i64, Uuid>, MigrationError> {
            self.snapshot_bodies()?;
            let mut snapshots = self.source.prepare(
                "SELECT f.pk, f.url, s.meta_json, s.body_blob_pk
                 FROM feed_snapshot s JOIN feed f ON f.pk = s.feed_pk",
            )?;
            let mut insert = self.target.prepare(
                "INSERT INTO feed (id, url, inner_json, body_blob_pk) VALUES (?, ?, ?, ?)",
            )?;
            let mut ids = HashMap::new();
            let mut rows = snapshots.query([])?;
            while let Some(row) = rows.next()? {
                let pk: i64 = row.get(0)?;
                let url: String = row.get(1)?;
                let meta: FeedMeta = serde_json::from_str(&row.get::<_, String>(2)?)?;
                let body_pk: i64 = row.get(3)?;
                let id = Uuid::now_v7();
                insert.execute(params![id.as_bytes(), url, meta.inner_json(&url), body_pk])?;
                ids.insert(pk, id);
            }
            Ok(ids)
        }

        fn subscriptions(&self, feeds: &HashMap<i64, Uuid>) -> Result<(), MigrationError> {
            let mut subscriptions = self.source.prepare(
                "SELECT feed_pk,
                        json_patch('{}', json_object('category', category, 'requirement', lower(requirement))),
                        CASE json_extract(crawl_policy_json, '$.polling.kind')
                            WHEN 'manual' THEN 'never'
                            WHEN 'interval' THEN 'every'
                        END,
                        json_extract(crawl_policy_json, '$.polling.interval_seconds'),
                        subscribed_at
                 FROM feed_subscription",
            )?;
            let mut insert = self.target.prepare(
                "INSERT INTO feed_subscription
                    (subscription_id, feed_id, labels, polling, polling_interval_seconds, subscribed_at)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )?;
            let mut rows = subscriptions.query([])?;
            while let Some(row) = rows.next()? {
                let Some(feed_id) = feeds.get(&row.get::<_, i64>(0)?) else {
                    continue;
                };
                insert.execute(params![
                    Uuid::now_v7().as_bytes(),
                    feed_id.as_bytes(),
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    timestamp(&row.get::<_, String>(4)?)?,
                ])?;
            }
            Ok(())
        }

        fn crawl_targets(&self, feeds: &HashMap<i64, Uuid>) -> Result<(), MigrationError> {
            let mut targets = self.source.prepare(
                "SELECT t.feed_pk, f.url, t.state,
                        CASE json_extract(t.effective_policy_json, '$.polling.kind')
                            WHEN 'manual' THEN 'never'
                            WHEN 'interval' THEN 'every'
                        END,
                        json_extract(t.effective_policy_json, '$.polling.interval_seconds'),
                        t.manual_requested_at
                 FROM crawl_target t JOIN feed f ON f.pk = t.feed_pk",
            )?;
            let mut target = self.target.prepare(
                "INSERT INTO crawl_target (feed_id, state, effective_policy, effective_policy_interval_seconds)
                 VALUES (?, ?, ?, ?)",
            )?;
            let mut request = self
                .target
                .prepare("INSERT INTO crawl_request (id, url, requested_at) VALUES (?, ?, ?)")?;
            let mut rows = targets.query([])?;
            while let Some(row) = rows.next()? {
                let Some(id) = feeds.get(&row.get::<_, i64>(0)?) else {
                    continue;
                };
                target.execute(params![
                    id.as_bytes(),
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                ])?;
                if let Some(at) = row.get::<_, Option<String>>(5)? {
                    request.execute(params![
                        Uuid::now_v7().as_bytes(),
                        row.get::<_, String>(1)?,
                        timestamp(&at)?
                    ])?;
                }
            }
            Ok(())
        }

        fn crawl_states(&self) -> Result<(), MigrationError> {
            let mut states = self.source.prepare(
                "SELECT f.url, c.last_started_at, c.last_finished_at, c.last_http_status,
                        c.last_error_kind, c.failure_streak, c.retry_after, c.etag, c.last_modified
                 FROM crawl_state c JOIN feed f ON f.pk = c.feed_pk
                 JOIN feed_snapshot s ON s.feed_pk = f.pk",
            )?;
            let mut insert = self.target.prepare(
                "INSERT INTO crawl_state (url, last_started_at, last_finished_at, last_http_status,
                    last_error_kind, failure_streak, retry_after, etag, last_modified)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )?;
            let mut rows = states.query([])?;
            while let Some(row) = rows.next()? {
                insert.execute(params![
                    row.get::<_, String>(0)?,
                    timestamp(&row.get::<_, String>(1)?)?,
                    timestamp(&row.get::<_, String>(2)?)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, Option<String>>(6)?
                        .as_deref()
                        .map(timestamp)
                        .transpose()?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                ])?;
            }
            Ok(())
        }

        fn snapshot_bodies(&self) -> Result<(), MigrationError> {
            let mut bodies = self.source.prepare(
                "SELECT pk, digest, compression_algo, uncompressed_len, bytes, created_at
                 FROM blob WHERE pk IN (SELECT body_blob_pk FROM feed_snapshot)",
            )?;
            let mut insert = self.target.prepare(
                "INSERT INTO blob (pk, digest, compression_algo, uncompressed_len, bytes, created_at)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )?;
            let mut rows = bodies.query([])?;
            while let Some(row) = rows.next()? {
                insert.execute(params![
                    row.get::<_, i64>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                    timestamp(&row.get::<_, String>(5)?)?,
                ])?;
            }
            Ok(())
        }
    }

    /// v0.4.0 stored the synd digest but discarded the publisher's ID and categories.
    #[derive(Deserialize)]
    struct Entry {
        #[serde(skip)]
        original_id: Option<String>,
        title: Option<Text>,
        updated: Option<String>,
        published: Option<String>,
        authors: Vec<Value>,
        links: Vec<Value>,
        content: Option<Value>,
        summary: Option<Summary>,
    }

    #[derive(Deserialize)]
    struct Summary {
        content: String,
        content_type: String,
        src: Option<String>,
    }

    impl Entry {
        fn inner_json(&self) -> String {
            let summary = self.summary.as_ref().map(|s| {
                json!({
                    "content_type": s.content_type,
                    "body": s.content,
                    "src": s.src.as_ref().map(|href| json!({ "href": href })),
                })
            });
            json!({
                "original_id": self.original_id,
                "title": title(self.title.as_ref()),
                "updated_at": self.updated,
                "published_at": self.published,
                "authors": self.authors,
                "links": self.links,
                "summary": summary,
                "content": self.content,
                "categories": [],
            })
            .to_string()
        }

        // Match 0001's ID generation where the old document still has the source field.
        fn id(&self, feed: Uuid, legacy_id: &str) -> String {
            let value = self
                .original_id
                .as_deref()
                .or_else(|| self.article_url())
                .or_else(|| title(self.title.as_ref()))
                .or_else(|| {
                    self.content.as_ref()?["body"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .or_else(|| {
                    self.summary
                        .as_ref()
                        .map(|s| s.content.trim())
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or(legacy_id);
            entry_id(feed, value)
        }

        fn article_url(&self) -> Option<&str> {
            let mut fallback = None;
            for link in &self.links {
                let Some(href) = link["href"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                match link["rel"].as_str() {
                    Some("alternate") => return Some(href),
                    None if link["media_type"].is_null() && fallback.is_none() => {
                        fallback = Some(href);
                    }
                    _ => {}
                }
            }
            fallback
        }
    }

    fn legacy_entry_id(url: &str, original: &str) -> String {
        let mut hash = Sha256::new();
        for field in ["synd-entry-id-input-v1", url, original] {
            hash.update(field.len().to_string().as_bytes());
            hash.update(b":");
            hash.update(field.as_bytes());
        }
        format!("synd:entry:v1:{}", digest_hex(hash))
    }

    fn entry_id(feed: Uuid, value: &str) -> String {
        digest_hex(
            Sha256::new()
                .chain_update(feed.as_bytes())
                .chain_update(value.as_bytes()),
        )
    }

    fn digest_hex(hash: Sha256) -> String {
        let digest = hash.finalize();
        let mut id = String::with_capacity(64);
        for byte in digest {
            write!(id, "{byte:02x}").expect("writing to a string cannot fail");
        }
        id
    }

    fn title(text: Option<&Text>) -> Option<&str> {
        text.map(|t| t.content.trim()).filter(|t| !t.is_empty())
    }

    fn timestamp(value: &str) -> Result<String, jiff::Error> {
        let at: Timestamp = value.parse()?;
        Ok(format!("{at:.9}"))
    }

    /// Only the v0.4.0 fields needed to construct 0001's `inner_json`.
    #[derive(Deserialize)]
    struct FeedMeta {
        feed_type: FeedType,
        title: Option<Text>,
        updated: Option<String>,
        published: Option<String>,
        authors: Vec<Value>,
        description: Option<Text>,
        links: Vec<Value>,
        generator: Option<Value>,
    }

    #[derive(Deserialize, Serialize)]
    enum FeedType {
        #[serde(rename(deserialize = "atom"))]
        Atom,
        #[serde(rename(deserialize = "j_s_o_n"))]
        Json,
        #[serde(rename(deserialize = "r_s_s0"))]
        Rss0,
        #[serde(rename(deserialize = "r_s_s1"))]
        Rss1,
        #[serde(rename(deserialize = "r_s_s2"))]
        Rss2,
    }

    #[derive(Deserialize)]
    struct Text {
        content: String,
    }

    impl FeedMeta {
        fn inner_json(&self, url: &str) -> String {
            json!({
                "url": url,
                "feed_type": self.feed_type,
                "title": title(self.title.as_ref()),
                "updated_at": self.updated,
                "published_at": self.published,
                "authors": self.authors,
                "description": self.description.as_ref().map(|t| &t.content),
                "links": self.links,
                "generator": self.generator,
            })
            .to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rusqlite::Connection;
    use sha2::{Digest, Sha384};
    use tempfile::tempdir;

    use super::{LEGACY_MIGRATIONS, MigrationError, MigrationState, import::Import};
    use crate::{RegistryDbError, sqlite::Db};

    #[tokio::test]
    async fn imports_legacy_data_without_replaying_events() -> anyhow::Result<()> {
        use crate::{RegistryDbResult, crawl::blob::BlobRef};
        use rusqlite::{OpenFlags, params};
        use sha2::{Digest, Sha256};
        use synd_domain::feed::{FeedType, FeedUrl};

        let dir = tempdir()?;
        let source = dir.path().join("legacy.db");
        let target = dir.path().join("toasty.db");
        create_legacy_db(&source)?;
        let body = b"opaque legacy body";
        let compressed = zstd::bulk::compress(body, 1)?;
        {
            let db = Connection::open(&source)?;
            db.execute(
                "INSERT INTO blob VALUES (42, ?, 'zstd', ?, ?, '2026-12-01T09:00:00+09:00')",
                params![
                    Sha256::digest(body).to_vec(),
                    i64::try_from(body.len())?,
                    compressed
                ],
            )?;
            db.execute_batch(
                "INSERT INTO feed VALUES (7, 'https://example.org/a'), (8, 'https://example.org/b'),
                                         (9, 'https://example.org/pending');",
            )?;
            db.execute_batch(
                r#"INSERT INTO feed_subscription
                   (subscriber_id, feed_pk, requirement, category, crawl_policy_json, subscribed_at)
                   VALUES
                   ('a', 7, 'MUST', 'Rust', '{"polling":{"kind":"interval","interval_seconds":3600}}', '2026-12-01T09:00:00.123+09:00'),
                   ('a', 8, NULL, NULL, '{"polling":{"kind":"manual"}}', '2026-12-01T00:00:00Z'),
                   ('a', 9, NULL, NULL, '{"polling":{"kind":"manual"}}', '2026-12-01T00:00:00Z');"#,
            )?;
            db.execute(
                "INSERT INTO feed_snapshot SELECT pk, json_set(?, '$.url', url), 42 FROM feed WHERE pk IN (7, 8)",
                [r#"{"feed_type":"r_s_s2","title":{"content":" Example ","content_type":"text/plain","src":null},
                     "updated":"2026-12-01T00:00:00Z","published":null,"authors":[{"name":"Author"}],
                     "description":{"content":"News","content_type":"text/plain","src":null},
                     "links":[{"href":"https://example.org/"}],"generator":null}"#],
            )?;
            seed_crawl_and_entries(&db)?;
        }
        let mut legacy = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut target_db = Connection::open(&target)?;
        target_db.execute_batch(include_str!("../../../db/migrations/0001_initial.sql"))?;
        Import::run(&mut legacy, &mut target_db)?;
        let inspect = target_db;
        let entry_id = check_entries(&inspect)?;
        check_crawl(&inspect)?;
        assert_eq!(
            inspect.query_one("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))?,
            0
        );
        let count: i64 =
            inspect.query_one("SELECT count(*) FROM feed_subscription", [], |row| {
                row.get(0)
            })?;
        assert_eq!(count, 2);
        let subscribed_at: String = inspect.query_one(
            "SELECT subscribed_at FROM feed_subscription WHERE feed_id = (SELECT id FROM feed WHERE url = 'https://example.org/a')
             AND polling = 'every' AND polling_interval_seconds = 3600
             AND json_extract(labels, '$.category') = 'Rust'
             AND json_extract(labels, '$.requirement') = 'must'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(subscribed_at, "2026-12-01T00:00:00.123000000Z");
        inspect.query_one(
            "SELECT 1 FROM feed_subscription WHERE feed_id = (SELECT id FROM feed WHERE url = 'https://example.org/b')
             AND polling = 'never' AND polling_interval_seconds IS NULL AND labels = '{}'",
            [],
            |_| Ok(()),
        )?;
        let pk = inspect.query_one(
            "SELECT pk FROM blob WHERE created_at = '2026-12-01T00:00:00.000000000Z' AND bytes = ?",
            [compressed],
            |row| row.get(0),
        )?;
        let counts: (i64, i64, i64, i64) = inspect.query_one(
            "SELECT (SELECT count(*) FROM blob), (SELECT count(*) FROM feed WHERE body_blob_pk = ?),
                    (SELECT count(*) FROM event_journal), (SELECT count(*) FROM event_cursor)",
            [pk], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        assert_eq!(counts, (1, 2, 0, 0));
        let db = Db::connect(&target).await?;
        let url = FeedUrl::parse("https://example.org/a")?;
        db.with_read_tx(async |tx| -> RegistryDbResult<()> {
            let feed = tx.find_feed_by_url(&url).await?.unwrap();
            assert!(tx.find_crawl_state(&url).await?.is_some());
            let mut entries = tx.find_entries(&[entry_id]).await?;
            let entry = entries.remove(&entry_id).unwrap();
            assert_eq!(entry.summary().unwrap().body.as_deref(), Some("Summary"));
            let (_, inner) = entry.into_parts();
            assert_eq!(
                synd_domain::EntryId::generate(feed.id(), &inner).unwrap(),
                entry_id
            );
            assert_eq!(feed.feed_type(), FeedType::Rss2);
            assert_eq!(feed.description(), Some("News"));
            assert_eq!(
                feed.updated_at(),
                Some("2026-12-01T00:00:00Z".parse().unwrap())
            );
            assert_eq!(feed.title().unwrap().as_str(), "Example");
            assert_eq!(tx.find_blob(BlobRef::new(pk)).await?, body);
            Ok(())
        })
        .await?;
        Ok(())
    }

    #[tokio::test]
    async fn imported_publisher_id_matches_the_next_crawl() -> anyhow::Result<()> {
        use rusqlite::params;
        use synd_domain::{EntryId, FeedId, feed::FeedUrl};
        use synd_feed::feed::service::FeedService;

        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        create_legacy_db(&path)?;
        let body = br#"<feed xmlns="http://www.w3.org/2005/Atom">
            <id>https://example.org/a</id><title>Example</title>
            <updated>2026-12-01T00:00:00Z</updated>
            <entry><id>tag:example.com,2026:123</id><title>News</title>
            <updated>2026-12-01T00:00:00Z</updated>
            <link href="https://example.org/article" rel="alternate"/></entry>
        </feed>"#;
        {
            let source = Connection::open(&path)?;
            source.execute(
                "INSERT INTO blob VALUES (1, x'00', 'zstd', ?, ?, '2026-12-01T00:00:00Z')",
                params![i64::try_from(body.len())?, zstd::bulk::compress(body, 3)?],
            )?;
            source.execute_batch(r#"
                INSERT INTO feed VALUES (1, 'https://example.org/a');
                INSERT INTO feed_snapshot VALUES (1, '{"feed_type":"atom","authors":[],"links":[]}', 1);
                INSERT INTO entry VALUES
                    ('synd:entry:v1:221af3a5d2239c8e7ab874b26ef33a1f0d9918d5b15cec6ff265fa545bc211d3',
                     1, '{"authors":[],"links":[{"href":"https://example.org/article","rel":"alternate"}]}',
                     '2026-12-01T00:00:00Z'),
                    ('other', 1, '{"authors":[],"links":[{"href":"https://example.org/article"}]}',
                     '2026-11-01T00:00:00Z');
                INSERT INTO feed_entry SELECT feed_pk, entry_id FROM entry WHERE entry_id != 'other';
            "#)?;
        }
        drop(Db::migrate_and_open(&path).await?);
        let db = Connection::open(path)?;
        let (feed, id, original): (Vec<u8>, String, String) = db.query_one(
            "SELECT feed_id, entry_id, json_extract(entry_json, '$.original_id')
             FROM entry JOIN feed_entry USING(feed_id, entry_id)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        assert_eq!(original, "tag:example.com,2026:123");
        db.query_one(
            "SELECT 1 FROM entry WHERE json_extract(entry_json, '$.original_id') IS NULL",
            [],
            |_| Ok(()),
        )?;
        let (_, entries) =
            FeedService::parse_body(FeedUrl::parse("https://example.org/a")?, &body[..])?;
        let feed = FeedId::from(uuid::Uuid::from_slice(&feed)?);
        assert_eq!(EntryId::generate(feed, &entries[0])?.to_string(), id);
        Ok(())
    }

    fn seed_crawl_and_entries(db: &Connection) -> rusqlite::Result<()> {
        db.execute_batch(r#"
            INSERT INTO crawl_target SELECT feed_pk, 'active', crawl_policy_json,
                CASE WHEN feed_pk != 8 THEN '2026-12-01T09:00:00+09:00' END FROM feed_subscription;
            INSERT INTO crawl_state VALUES (7, '2026-12-01T00:00:00Z', '2026-12-01T00:00:01Z',
                429, 'http_rate_limited', 1, '2026-12-01T00:01:00Z', 'tag', 'last');
            INSERT INTO entry (entry_id, feed_pk, entry_json, order_time) VALUES
                ('current', 7, '{"authors":[],"links":[{"href":"https://example.org/article"}],
                    "summary":{"content":"Summary","content_type":"text/plain","src":"https://example.org/s"}}',
                    '2026-12-01T09:00:00.000000001+09:00'),
                ('old', 7, '{"authors":[],"links":[{"href":"https://example.org/article"}]}',
                    '2026-12-01T00:00:00Z');
            INSERT INTO feed_entry VALUES (7, 'current');
            INSERT INTO timeline VALUES ('a', 5);
            INSERT INTO timeline_entry SELECT 'a', entry_id, order_time,
                CASE entry_id WHEN 'old' THEN 4 ELSE 5 END, entry_id = 'old' FROM entry;
            INSERT INTO event_journal (occurred_at, payload_json)
                VALUES ('2026-12-01T00:00:00Z', '{"type":"old"}');
            INSERT INTO event_cursor VALUES ('legacy', 1);
        "#)
    }

    fn check_crawl(db: &Connection) -> rusqlite::Result<()> {
        db.query_one(
            "SELECT 1 FROM crawl_request WHERE url = 'https://example.org/a'
             AND requested_at = '2026-12-01T00:00:00.000000000Z'",
            [],
            |_| Ok(()),
        )?;
        db.query_one("SELECT 1 FROM crawl_request", [], |_| Ok(()))?;
        db.query_one(
            "SELECT 1 FROM crawl_target WHERE state = 'active' AND effective_policy = 'every'
             AND effective_policy_interval_seconds = 3600",
            [],
            |_| Ok(()),
        )?;
        db.query_one(
            "SELECT 1 FROM crawl_target WHERE state = 'active' AND effective_policy = 'never'",
            [],
            |_| Ok(()),
        )?;
        db.query_one(
            "SELECT 1 FROM crawl_state WHERE retry_after = '2026-12-01T00:01:00.000000000Z'
             AND failure_streak = 1 AND etag = 'tag' AND last_modified = 'last'",
            [],
            |_| Ok(()),
        )
    }

    fn check_entries(db: &Connection) -> anyhow::Result<synd_domain::EntryId> {
        let id: String = db.query_one(
            "SELECT e.entry_id FROM entry e JOIN feed_entry USING(entry_id)
             JOIN timeline_entry t USING(entry_id) JOIN timeline USING(timeline_id)
             WHERE name = 'all' AND last_seq = 5 AND seq = 5 AND NOT deleted
             AND t.order_time = e.order_time AND e.order_time = '2026-12-01T00:00:00.000000001Z'",
            [],
            |row| row.get(0),
        )?;
        db.query_one(
            "SELECT 1 FROM timeline_entry WHERE deleted AND seq = 4
             AND order_time = '2026-12-01T00:00:00.000000000Z'
             AND entry_id NOT IN (SELECT entry_id FROM feed_entry)",
            [],
            |_| Ok(()),
        )?;
        Ok(id.parse()?)
    }

    #[test]
    fn failed_import_rolls_back_the_entire_copy() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let source = dir.path().join("legacy.db");
        create_legacy_db(&source)?;
        let mut legacy = Connection::open(source)?;
        legacy.execute_batch(
            "INSERT INTO timeline VALUES ('a', 5);
             INSERT INTO feed VALUES (1, 'https://example.org/');
             INSERT INTO blob VALUES (1, x'00', 'zstd', 1, x'00', '2026-12-01T00:00:00Z');
             INSERT INTO feed_snapshot VALUES (1, '{}', 1);",
        )?;
        let mut target = Connection::open_in_memory()?;
        target.execute_batch(include_str!("../../../db/migrations/0001_initial.sql"))?;
        assert!(matches!(
            Import::run(&mut legacy, &mut target),
            Err(MigrationError::Json(_))
        ));
        assert_eq!(
            target.query_one("SELECT count(*) FROM blob", [], |r| r.get::<_, i64>(0))?,
            0
        );
        Ok(())
    }

    fn create_legacy_db(path: &Path) -> rusqlite::Result<()> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "CREATE TABLE _sqlx_migrations (
                version INTEGER PRIMARY KEY, success BOOLEAN NOT NULL, checksum BLOB NOT NULL
            )",
        )?;
        for (version, sql) in LEGACY_MIGRATIONS {
            db.execute_batch(sql)?;
            db.execute(
                "INSERT INTO _sqlx_migrations (version, success, checksum) VALUES (?, TRUE, ?)",
                (version, Sha384::digest(sql).as_slice()),
            )?;
        }
        Ok(())
    }

    #[test]
    fn rejects_changed_migration_history() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        create_legacy_db(&path)?;
        let db = Connection::open(path)?;
        db.execute(
            "UPDATE _sqlx_migrations SET checksum = x'00' WHERE version = 5",
            [],
        )?;
        assert!(matches!(
            MigrationState::detect_legacy(&db),
            Err(MigrationError::UnsupportedSqlx)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn backs_up_legacy_wal_and_switches_once() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        create_legacy_db(&path)?;
        let old = Connection::open(&path)?;
        old.pragma_update(None, "journal_mode", "wal")?;
        old.execute("INSERT INTO timeline VALUES ('a', 42)", [])?;
        drop(Db::migrate_and_open(&path).await?);
        drop(old);
        drop(Db::migrate_and_open(&path).await?);
        let db = Connection::open(&path)?;
        db.query_one(
            "SELECT 1 FROM timeline WHERE name = 'all' AND last_seq = 42",
            [],
            |_| Ok(()),
        )?;
        let backups = std::fs::read_dir(dir.path())?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|f| f.file_name().to_string_lossy().starts_with("synd-v0.4.0-"))
            .collect::<Vec<_>>();
        assert_eq!(backups.len(), 1);
        let backup = Connection::open(backups[0].path())?;
        MigrationState::detect_legacy(&backup)?;
        backup.query_one(
            "SELECT 1 FROM timeline WHERE subscriber_id = 'a' AND last_seq = 42",
            [],
            |_| Ok(()),
        )?;
        Ok(())
    }

    #[tokio::test]
    async fn refuses_to_install_if_the_source_changed() -> anyhow::Result<()> {
        use crate::sqlite::migration::StagedImport;

        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        create_legacy_db(&path)?;
        let staging = tempdir()?;
        drop(Db::migrate_and_open(&staging.path().join("synd.db")).await?);
        let staged = StagedImport::copy(path.clone(), staging)?;
        let writer = Connection::open(&path)?;
        writer.execute("INSERT INTO timeline VALUES ('a', 42)", [])?;
        assert!(matches!(
            staged.install(),
            Err(MigrationError::SourceChanged)
        ));
        MigrationState::detect_legacy(&writer)?;
        writer.query_one("SELECT 1 FROM timeline WHERE last_seq = 42", [], |_| Ok(()))?;
        Ok(())
    }

    #[tokio::test]
    async fn failed_startup_preserves_the_legacy_database() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        create_legacy_db(&path)?;
        Connection::open(&path)?.execute_batch(
            "INSERT INTO feed VALUES (1, 'https://example.org/');
             INSERT INTO blob VALUES (1, x'00', 'zstd', 1, x'00', '2026-12-01T00:00:00Z');
             INSERT INTO feed_snapshot VALUES (1, '{}', 1);",
        )?;
        let before = std::fs::read(&path)?;
        let Err(RegistryDbError::Permanent(err)) = Db::migrate_and_open(&path).await else {
            panic!("expected invalid feed metadata to abort startup");
        };
        assert!(matches!(
            err.downcast_ref::<MigrationError>(),
            Some(MigrationError::Json(_))
        ));
        assert_eq!(std::fs::read(&path)?, before);
        MigrationState::detect_legacy(&Connection::open(path)?)?;
        Ok(())
    }

    #[test]
    fn checks_subscribers_across_timelines_and_subscriptions() -> anyhow::Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("synd.db");
        create_legacy_db(&path)?;
        let db = Connection::open(path)?;
        db.execute_batch(
            "INSERT INTO timeline (subscriber_id) VALUES ('a');
             INSERT INTO feed (pk, url) VALUES (1, 'https://example.org/');
             INSERT INTO feed_subscription (subscriber_id, feed_pk, crawl_policy_json, subscribed_at)
             VALUES ('a', 1, '{}', '2026-12-01T00:00:00Z');",
        )?;
        assert!(matches!(
            MigrationState::detect_legacy(&db)?,
            MigrationState::V0_4_0
        ));
        db.execute("UPDATE feed_subscription SET subscriber_id = 'b'", [])?;
        assert!(matches!(
            MigrationState::detect_legacy(&db),
            Err(MigrationError::MultipleSubscribers)
        ));
        Ok(())
    }
}
