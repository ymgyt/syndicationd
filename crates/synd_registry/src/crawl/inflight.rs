use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use super::job::CrawlJobId;
use synd_domain::feed::FeedUrl;

/// In-process guard against dispatching a feed that is already being crawled.
///
/// Not persisted: a crash loses only the guard, and the next scheduler pass
/// re-derives due feeds from durable state (worst case: one duplicate crawl).
#[derive(Debug, Clone, Default)]
pub(crate) struct InflightCrawls {
    inner: Arc<Mutex<HashMap<FeedUrl, CrawlJobId>>>,
}

impl InflightCrawls {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn contains(&self, feed_url: &FeedUrl) -> bool {
        self.inner
            .lock()
            .expect("inflight lock is never poisoned")
            .contains_key(feed_url)
    }

    /// Claims the feed for one crawl. `None` while a claim is outstanding.
    pub(crate) fn try_claim(
        &self,
        feed_url: &FeedUrl,
        job_id: &CrawlJobId,
    ) -> Option<InflightGuard> {
        let mut jobs = self.inner.lock().expect("inflight lock is never poisoned");
        if jobs.contains_key(feed_url) {
            return None;
        }
        jobs.insert(feed_url.clone(), job_id.clone());
        Some(InflightGuard {
            inflight: self.clone(),
            job_id: Some(job_id.clone()),
        })
    }

    pub(super) fn complete(&self, job_id: &CrawlJobId) {
        self.release(job_id);
    }

    fn release(&self, job_id: &CrawlJobId) {
        // A replayed completion must never release a newer job for this URL.
        self.inner
            .lock()
            .expect("inflight lock is never poisoned")
            .retain(|_, id| id != job_id);
    }
}

/// Releases a cancelled or failed dispatch until its result has been committed.
#[derive(Debug)]
pub(crate) struct InflightGuard {
    inflight: InflightCrawls,
    job_id: Option<CrawlJobId>,
}

impl InflightGuard {
    pub(super) fn hand_off_to_projection(mut self) {
        self.job_id = None;
    }
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        if let Some(id) = &self.job_id {
            self.inflight.release(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inflight_claim_is_exclusive_until_dropped() {
        let inflight = InflightCrawls::new();
        let feed_url = FeedUrl::parse("https://example.com/feed.xml").unwrap();

        let guard = inflight
            .try_claim(&feed_url, &CrawlJobId::generate())
            .expect("first claim");
        assert!(
            inflight
                .try_claim(&feed_url, &CrawlJobId::generate())
                .is_none()
        );

        drop(guard);
        assert!(
            inflight
                .try_claim(&feed_url, &CrawlJobId::generate())
                .is_some()
        );
    }
}
