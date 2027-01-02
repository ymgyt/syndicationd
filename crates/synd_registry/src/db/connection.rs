use std::{path::Path, time::Duration};

use toasty::models;
use toasty_driver_sqlite::{JournalMode, Sqlite};
use tracing::debug;

use super::Db;
use crate::RegistryDbResult;

const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const SQLITE_MAX_CONNECTIONS: usize = 1;

impl Db {
    pub(super) async fn connect(path: &Path) -> RegistryDbResult<Self> {
        use super::model::{
            Blob, CrawlJobCrawlRequest, CrawlRequest, CrawlResult, CrawlState, CrawlTarget, Entry,
            EventCursor, EventJournal, Feed, FeedEntry, Subscription, SubscriptionRequest,
            SubscriptionRequestCrawl, Timeline, TimelineEntry,
        };
        debug!(database = %path.display(), "Connecting to SQLite");
        let inner = toasty::Db::builder()
            .models(models!(
                Blob,
                CrawlJobCrawlRequest,
                CrawlRequest,
                CrawlResult,
                Feed,
                CrawlTarget,
                CrawlState,
                FeedEntry,
                Entry,
                EventJournal,
                EventCursor,
                Subscription,
                SubscriptionRequest,
                SubscriptionRequestCrawl,
                Timeline,
                TimelineEntry
            ))
            .max_pool_size(SQLITE_MAX_CONNECTIONS)
            .build(
                Sqlite::open(path)
                    .journal_mode(JournalMode::Wal)
                    .busy_timeout(SQLITE_BUSY_TIMEOUT),
            )
            .await?;
        Ok(Self { inner })
    }
}
