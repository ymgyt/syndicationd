use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use synd_feed::{
    feed::service::{FeedConditionalFetch, FeedFetchFailure, FeedHttpResponse, FeedHttpStatus},
    types::FeedUrl,
};

use super::{blob::BlobRef, job::CrawlJobId};

/// One job's HTTP observations, available before parsing or identifying the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CrawlResult {
    pub job_id: CrawlJobId,
    pub feed_url: FeedUrl,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub conditional: FeedConditionalFetch,
    pub outcome: CrawlOutcome,
}

/// A complete body may still be an HTTP error or an invalid feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CrawlOutcome {
    Fetched {
        response: CrawlResponse,
        body: BlobRef,
    },
    NotModified(CrawlResponse),
    BodyReadFailed {
        response: CrawlResponse,
        failure: FeedFetchFailure,
    },
    FetchFailed(FeedFetchFailure),
}

impl CrawlOutcome {
    /// The client handles 304 before attempting to read a body.
    pub(crate) fn validate(&self) -> Result<(), InvalidCrawlOutcome> {
        match self {
            Self::NotModified(response) if response.status.as_u16() != 304 => {
                Err(InvalidCrawlOutcome)
            }
            Self::Fetched { response, .. } | Self::BodyReadFailed { response, .. }
                if response.status.as_u16() == 304 =>
            {
                Err(InvalidCrawlOutcome)
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("inconsistent HTTP response, body and failure for crawl")]
pub(crate) struct InvalidCrawlOutcome;

/// Response facts retained across the handoff to completion processing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CrawlResponse {
    pub response_url: FeedUrl,
    pub status: FeedHttpStatus,
    pub fetched_at: DateTime<Utc>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub retry_after: Option<String>,
}

impl From<FeedHttpResponse> for CrawlResponse {
    fn from(response: FeedHttpResponse) -> Self {
        Self {
            response_url: response.response_url,
            status: response.status,
            fetched_at: response.fetched_at,
            etag: response.headers.etag,
            last_modified: response.headers.last_modified,
            retry_after: response.headers.retry_after,
        }
    }
}
