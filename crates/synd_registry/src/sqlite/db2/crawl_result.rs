use toasty::Json;

use super::{
    CHUNK_SIZE, Transaction,
    model::{self, AsDb, CrawlJobCrawlRequest, db_timestamp},
};
use crate::{
    RegistryDbError, RegistryDbResult,
    crawl::{
        job::{CrawlJob, CrawlJobId},
        result::{CrawlOutcome, CrawlResult},
    },
};

impl Transaction<'_> {
    pub(crate) async fn insert_crawl_result(
        &mut self,
        result: CrawlResult,
    ) -> RegistryDbResult<()> {
        result
            .outcome
            .validate()
            .map_err(RegistryDbError::permanent)?;
        let (response, body_blob_pk, failure) = match result.outcome {
            CrawlOutcome::Fetched { response, body } => (Some(response), Some(body.pk()), None),
            CrawlOutcome::NotModified(response) => (Some(response), None, None),
            CrawlOutcome::BodyReadFailed { response, failure } => {
                (Some(response), None, Some(failure))
            }
            CrawlOutcome::FetchFailed(failure) => (None, None, Some(failure)),
        };
        model::CrawlResult::create()
            .job_id(result.job_id.as_str())
            .url(model::FeedUrl::from(&result.feed_url))
            .started_at(db_timestamp(result.started_at)?)
            .finished_at(db_timestamp(result.finished_at)?)
            .if_none_match(result.conditional.etag)
            .if_modified_since(result.conditional.last_modified)
            .response(response.map(Json))
            .body_blob_pk(body_blob_pk)
            .failure(failure.map(Json))
            .exec(&mut self.inner)
            .await?;

        Ok(())
    }

    /// Record the job's selected requests in the same transaction as its result.
    pub(crate) async fn insert_crawl_job_crawl_requests(
        &mut self,
        job: &CrawlJob,
    ) -> RegistryDbResult<()> {
        for ids in job.request_ids.chunks(CHUNK_SIZE) {
            let mut insert = CrawlJobCrawlRequest::create_many();
            for id in ids {
                insert =
                    insert.with_item(|row| row.job_id(job.job_id.as_str()).request_id(id.as_db()));
            }
            insert.exec(&mut self.inner).await?;
        }
        Ok(())
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "pending CrawlCompletionProj integration")
    )]
    pub(crate) async fn find_crawl_result(
        &mut self,
        job_id: &CrawlJobId,
    ) -> RegistryDbResult<Option<CrawlResult>> {
        model::CrawlResult::filter_by_job_id(job_id.as_str())
            .first()
            .exec(&mut self.inner)
            .await?
            .map(CrawlResult::try_from)
            .transpose()
    }
}
