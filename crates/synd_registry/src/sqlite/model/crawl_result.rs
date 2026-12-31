use jiff::Timestamp;
use synd_feed::feed::service::{FeedConditionalFetch, FeedFetchFailure, FeedHttpStatus};
use toasty::{Deferred, Embed, Model};

use super::{crawl_request::CrawlRequestId, decode_fetch_failure_kind};
use crate::{
    RegistryDbError,
    crawl::{
        blob::BlobRef,
        job::CrawlJobId,
        result::{self, CrawlOutcome, CrawlResponse, InvalidCrawlOutcome},
    },
};

/// Stored HTTP attempt, independent of feed registration and request lifetime.
#[derive(Debug, Model)]
#[table = "crawl_result"]
pub(crate) struct CrawlResult {
    #[key]
    job_id: String,
    url: String,
    started_at: Timestamp,
    finished_at: Timestamp,
    if_none_match: Option<String>,
    if_modified_since: Option<String>,
    response: Option<CrawlHttpResponse>,
    body_blob_pk: Option<i64>,
    failure: Option<CrawlFetchFailure>,
}

#[derive(Debug, Clone, Embed)]
pub(crate) struct CrawlHttpResponse {
    url: String,
    status: u16,
    fetched_at: Timestamp,
    etag: Option<String>,
    last_modified: Option<String>,
    retry_after: Option<String>,
}

impl From<CrawlResponse> for CrawlHttpResponse {
    fn from(response: CrawlResponse) -> Self {
        Self {
            url: response.response_url.as_str().to_owned(),
            status: response.status.as_u16(),
            fetched_at: response.fetched_at,
            etag: response.etag,
            last_modified: response.last_modified,
            retry_after: response.retry_after,
        }
    }
}

impl TryFrom<CrawlHttpResponse> for CrawlResponse {
    type Error = RegistryDbError;

    fn try_from(response: CrawlHttpResponse) -> Result<Self, Self::Error> {
        Ok(Self {
            response_url: response.url.parse().map_err(RegistryDbError::permanent)?,
            status: FeedHttpStatus::new(response.status),
            fetched_at: response.fetched_at,
            etag: response.etag,
            last_modified: response.last_modified,
            retry_after: response.retry_after,
        })
    }
}

#[derive(Debug, Clone, Embed)]
pub(crate) struct CrawlFetchFailure {
    kind: String,
    message: String,
}

impl From<FeedFetchFailure> for CrawlFetchFailure {
    fn from(failure: FeedFetchFailure) -> Self {
        Self {
            kind: failure.kind.as_str().to_owned(),
            message: failure.message,
        }
    }
}

impl TryFrom<CrawlFetchFailure> for FeedFetchFailure {
    type Error = RegistryDbError;

    fn try_from(failure: CrawlFetchFailure) -> Result<Self, Self::Error> {
        let kind = decode_fetch_failure_kind(&failure.kind).map_err(RegistryDbError::permanent)?;
        Ok(Self {
            kind,
            message: failure.message,
        })
    }
}

impl TryFrom<CrawlResult> for result::CrawlResult {
    type Error = RegistryDbError;

    fn try_from(row: CrawlResult) -> Result<Self, Self::Error> {
        let response = row.response.map(CrawlResponse::try_from).transpose()?;
        let failure = row.failure.map(FeedFetchFailure::try_from).transpose()?;
        let outcome = match (response, row.body_blob_pk, failure) {
            (Some(response), Some(pk), None) => CrawlOutcome::Fetched {
                response,
                body: BlobRef::new(pk),
            },
            (Some(response), None, None) => CrawlOutcome::NotModified(response),
            (Some(response), None, Some(failure)) => {
                CrawlOutcome::BodyReadFailed { response, failure }
            }
            (None, None, Some(failure)) => CrawlOutcome::FetchFailed(failure),
            _ => return Err(RegistryDbError::permanent(InvalidCrawlOutcome)),
        };
        outcome.validate().map_err(RegistryDbError::permanent)?;
        Ok(Self {
            job_id: CrawlJobId::new(row.job_id),
            feed_url: row.url.parse().map_err(RegistryDbError::permanent)?,
            started_at: row.started_at,
            finished_at: row.finished_at,
            conditional: FeedConditionalFetch {
                etag: row.if_none_match,
                last_modified: row.if_modified_since,
            },
            outcome,
        })
    }
}

/// One request served by an attempt, including retries and shared fetches.
#[derive(Debug, Model)]
#[table = "crawl_job_crawl_request"]
#[key(job_id, request_id)]
pub(crate) struct CrawlJobCrawlRequest {
    job_id: String,
    #[belongs_to(key = job_id, references = job_id)]
    result: Deferred<CrawlResult>,
    request_id: CrawlRequestId,
}
