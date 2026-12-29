use synd_feed::feed::service::{FeedConditionalFetch, FeedFetchFailure};
use toasty::{Deferred, Json, Model, stmt::Timestamp};

use super::{FeedUrl, crawl_request::CrawlRequestId, utc_datetime};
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
    url: FeedUrl,
    started_at: Timestamp,
    finished_at: Timestamp,
    if_none_match: Option<String>,
    if_modified_since: Option<String>,
    #[column("response_json", type = text)]
    response: Option<Json<CrawlResponse>>,
    body_blob_pk: Option<i64>,
    #[column("failure_json", type = text)]
    failure: Option<Json<FeedFetchFailure>>,
}

impl TryFrom<CrawlResult> for result::CrawlResult {
    type Error = RegistryDbError;

    fn try_from(row: CrawlResult) -> Result<Self, Self::Error> {
        let outcome = match (row.response, row.body_blob_pk, row.failure) {
            (Some(Json(response)), Some(pk), None) => CrawlOutcome::Fetched {
                response,
                body: BlobRef::new(pk),
            },
            (Some(Json(response)), None, None) => CrawlOutcome::NotModified(response),
            (Some(Json(response)), None, Some(Json(failure))) => {
                CrawlOutcome::BodyReadFailed { response, failure }
            }
            (None, None, Some(Json(failure))) => CrawlOutcome::FetchFailed(failure),
            _ => return Err(RegistryDbError::permanent(InvalidCrawlOutcome)),
        };
        outcome.validate().map_err(RegistryDbError::permanent)?;
        Ok(Self {
            job_id: CrawlJobId::new(row.job_id),
            feed_url: row.url.try_into().map_err(RegistryDbError::permanent)?,
            started_at: utc_datetime(row.started_at),
            finished_at: utc_datetime(row.finished_at),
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
