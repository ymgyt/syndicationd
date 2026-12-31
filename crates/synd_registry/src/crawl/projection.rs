use jiff::Timestamp;

use super::{completion::CrawlCompletion, inflight::InflightCrawls, result::CrawlOutcome};
use crate::{
    RegistryDbError,
    journal::{
        ClassifyError, CrawlJobFinishedEvent, EventInput, EventType, InternalEvent, Processor,
        ProcessorError, ProcessorId, ProcessorResult, Projector, RegistryEvent,
    },
    sqlite::Transaction,
};

impl EventInput for CrawlJobFinishedEvent {
    const INTERESTS: &'static [EventType] = &[Self::TYPE];

    fn from_event(event: InternalEvent, _: Timestamp) -> ProcessorResult<Self> {
        match event {
            InternalEvent::CrawlJobFinished(finished) => Ok(finished),
            other => Err(ProcessorError::unexpected_input(
                "crawl job finished event",
                &other,
            )),
        }
    }
}

/// Applies a recorded HTTP result to the feed and the requests selected for this job.
pub(crate) struct CrawlCompletionProj {
    inflight: InflightCrawls,
}

impl CrawlCompletionProj {
    pub(crate) fn new(inflight: InflightCrawls) -> Self {
        Self { inflight }
    }

    async fn complete(
        tx: &mut Transaction<'_>,
        event: &CrawlJobFinishedEvent,
    ) -> ProcessorResult<Vec<InternalEvent>> {
        let result = tx.find_crawl_result(&event.job_id).await?.ok_or_else(|| {
            RegistryDbError::invariant(format!("missing result for crawl {}", event.job_id))
        })?;
        let previous = tx.find_crawl_state(&result.feed_url).await?;
        let bytes = match &result.outcome {
            CrawlOutcome::Fetched { response, body } if response.status.is_success() => {
                Some(tx.find_blob(*body).await?)
            }
            _ => None,
        };
        let completion = CrawlCompletion::classify(result, previous.as_ref(), bytes.as_deref());
        tx.save_crawl_state(completion.state).await?;
        tx.delete_crawl_requests(&event.request_ids).await?;
        Ok(completion
            .fetched
            .into_iter()
            .map(InternalEvent::FeedFetched)
            .collect())
    }
}

impl Processor for CrawlCompletionProj {
    type Input = CrawlJobFinishedEvent;

    fn id(&self) -> ProcessorId {
        ProcessorId::CrawlCompletionProjection
    }
}

impl Projector for CrawlCompletionProj {
    async fn project(
        &mut self,
        tx: &mut Transaction<'_>,
        event: Self::Input,
    ) -> ProcessorResult<Vec<InternalEvent>> {
        let outcome = Self::complete(tx, &event).await;
        if !outcome.as_ref().is_err_and(ClassifyError::is_retryable) {
            // JournalWorker commits after projection. A concurrent scheduler may
            // still observe the previous state and dispatch a duplicate.
            self.inflight.complete(&event.job_id);
        }
        outcome
    }
}
