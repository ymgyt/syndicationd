use toasty::{Deferred, Model, stmt::Timestamp};

use super::{Feed, FeedPk};

/// The last completed crawl for a feed, including its HTTP cache validators.
#[derive(Debug, Model)]
#[table = "crawl_state"]
pub(crate) struct CrawlState {
    #[key]
    feed_pk: FeedPk,
    #[belongs_to(key = feed_pk, references = pk)]
    feed: Deferred<Feed>,
    pub(crate) last_started_at: Timestamp,
    pub(crate) last_finished_at: Timestamp,
    pub(crate) last_http_status: Option<i64>,
    pub(crate) last_error_kind: Option<String>,
    pub(crate) failure_streak: i64,
    pub(crate) retry_after: Option<Timestamp>,
    pub(crate) etag: Option<String>,
    pub(crate) last_modified: Option<String>,
}
