use jiff::Timestamp;
use synd_domain::feed::FeedUrl;

use crate::{
    crawl::{blob::BlobRef, job::CrawlJobId},
    journal::FeedFetchedEvent,
};

/// Accepted crawl body used to derive the current feed state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FeedSource {
    pub(crate) feed_url: FeedUrl,
    pub(crate) crawl_job_id: CrawlJobId,
    pub(crate) body_blob: BlobRef,
    pub(crate) seen_at: Timestamp,
}

impl From<FeedFetchedEvent> for FeedSource {
    fn from(event: FeedFetchedEvent) -> Self {
        Self {
            feed_url: event.feed_url,
            crawl_job_id: event.job_id,
            body_blob: event.body_blob,
            seen_at: event.fetched_at,
        }
    }
}
