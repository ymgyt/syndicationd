use chrono::{DateTime, Utc};

use super::{completion::CrawlCompletion, inflight::InflightCrawls, result::CrawlOutcome};
use crate::{
    RegistryDbError,
    event::{
        ClassifyError, CrawlJobFinishedEvent, Event, EventInput, EventType, Processor,
        ProcessorError, ProcessorId, ProcessorResult, Projector, RegistryEvent,
    },
    sqlite::db2,
};

impl EventInput for CrawlJobFinishedEvent {
    const INTERESTS: &'static [EventType] = &[Self::TYPE];

    fn from_event(event: Event, _: DateTime<Utc>) -> ProcessorResult<Self> {
        match event {
            Event::CrawlJobFinished(finished) => Ok(finished),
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
        tx: &mut db2::Transaction<'_>,
        event: &CrawlJobFinishedEvent,
    ) -> ProcessorResult<Vec<Event>> {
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
            .map(Event::FeedFetched)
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
        tx: &mut db2::Transaction<'_>,
        event: Self::Input,
    ) -> ProcessorResult<Vec<Event>> {
        let outcome = Self::complete(tx, &event).await;
        if !outcome.as_ref().is_err_and(ClassifyError::is_retryable) {
            // JournalWorker commits after projection. A concurrent scheduler may
            // still observe the previous state and dispatch a duplicate.
            self.inflight.complete(&event.job_id);
        }
        outcome
    }
}
