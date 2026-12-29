use synd_feed::{feed::service::FeedConditionalFetch, types};
use toasty::{
    Model,
    schema::QueryMany,
    stmt::{Timestamp, in_list},
};

use self::decode::{decode_error, decode_health, decode_http_status};
use super::{FeedUrl, utc_datetime};
use crate::{
    RegistryDbError,
    crawl::state::{self, LastCrawlResult},
};

mod decode;

/// The last completed crawl for a URL, including its HTTP cache validators.
#[derive(Debug, Model)]
#[table = "crawl_state"]
pub(crate) struct CrawlState {
    #[key]
    pub(crate) url: FeedUrl,
    pub(crate) last_started_at: Timestamp,
    pub(crate) last_finished_at: Timestamp,
    pub(crate) last_http_status: Option<i64>,
    pub(crate) last_error_kind: Option<String>,
    pub(crate) failure_streak: i64,
    pub(crate) retry_after: Option<Timestamp>,
    pub(crate) etag: Option<String>,
    pub(crate) last_modified: Option<String>,
}

impl CrawlState {
    pub(crate) fn for_urls(urls: Vec<FeedUrl>) -> QueryMany<Self> {
        Self::filter(in_list(Self::fields().url(), urls))
    }
}

impl TryFrom<CrawlState> for state::CrawlState {
    type Error = RegistryDbError;

    fn try_from(row: CrawlState) -> Result<Self, Self::Error> {
        let last = LastCrawlResult::try_from(&row)?;
        Ok(Self {
            feed_url: types::FeedUrl::try_from(row.url).map_err(RegistryDbError::permanent)?,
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
