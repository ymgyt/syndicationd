use synd_feed::{feed::service::FeedConditionalFetch, types::FeedUrl};
use toasty::{Model, stmt::Timestamp};

use super::{Feed, FeedPk, utc_datetime};
use crate::{
    RegistryDbError,
    crawl::state::{self, LastCrawlResult},
    db::crawl_state::{decode_error, decode_health, decode_http_status},
};

/// The last completed crawl for a feed, including its HTTP cache validators.
#[derive(Debug, Model)]
#[table = "crawl_state"]
pub(crate) struct CrawlState {
    #[key]
    feed_pk: FeedPk,
    #[belongs_to(key = feed_pk, references = pk)]
    pub(crate) feed: Feed,
    pub(crate) last_started_at: Timestamp,
    pub(crate) last_finished_at: Timestamp,
    pub(crate) last_http_status: Option<i64>,
    pub(crate) last_error_kind: Option<String>,
    pub(crate) failure_streak: i64,
    pub(crate) retry_after: Option<Timestamp>,
    pub(crate) etag: Option<String>,
    pub(crate) last_modified: Option<String>,
}

impl TryFrom<CrawlState> for state::CrawlState {
    type Error = RegistryDbError;

    fn try_from(row: CrawlState) -> Result<Self, Self::Error> {
        let last = LastCrawlResult::try_from(&row)?;
        Ok(Self {
            feed_url: FeedUrl::try_from(row.feed.url).map_err(RegistryDbError::permanent)?,
            last,
            health: decode_health(row.failure_streak)?,
            conditional: FeedConditionalFetch {
                etag: row.etag,
                last_modified: row.last_modified,
            },
        })
    }
}

impl TryFrom<&CrawlState> for LastCrawlResult {
    type Error = RegistryDbError;

    fn try_from(row: &CrawlState) -> Result<Self, Self::Error> {
        Ok(Self {
            started_at: utc_datetime(row.last_started_at),
            finished_at: utc_datetime(row.last_finished_at),
            http_status: decode_http_status(row.last_http_status)?,
            error: decode_error(row.last_error_kind.as_deref())?,
            retry_after: row.retry_after.map(utc_datetime),
        })
    }
}
