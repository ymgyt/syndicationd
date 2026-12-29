use chrono::DateTime;
use toasty::{Embed, Model};
use uuid::Uuid;

use super::{AsDb, FeedUrl};
use crate::{RegistryDbError, crawl::request};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
pub(crate) struct CrawlRequestId(Uuid);

impl From<CrawlRequestId> for request::CrawlRequestId {
    fn from(id: CrawlRequestId) -> Self {
        id.0.into()
    }
}

impl AsDb for request::CrawlRequestId {
    type Db = CrawlRequestId;

    fn as_db(&self) -> CrawlRequestId {
        CrawlRequestId(self.as_uuid())
    }
}

/// Pending requests are keyed by ID so the same URL can be requested repeatedly.
#[derive(Debug, Model)]
#[table = "crawl_request"]
pub(crate) struct CrawlRequest {
    #[key]
    id: CrawlRequestId,
    url: FeedUrl,
    requested_at: i64,
}

impl TryFrom<CrawlRequest> for request::CrawlRequest {
    type Error = RegistryDbError;

    fn try_from(row: CrawlRequest) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id.into(),
            url: row.url.try_into().map_err(RegistryDbError::permanent)?,
            requested_at: DateTime::from_timestamp_micros(row.requested_at)
                .ok_or_else(|| RegistryDbError::invariant("invalid crawl request timestamp"))?,
        })
    }
}
