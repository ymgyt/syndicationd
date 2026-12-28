use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use synd_feed::types::FeedUrl;

/// In-process guard against dispatching a feed that is already being crawled.
///
/// Not persisted: a crash loses only the guard, and the next scheduler pass
/// re-derives due feeds from durable state (worst case: one duplicate crawl).
#[derive(Debug, Clone, Default)]
pub(crate) struct InflightCrawls {
    inner: Arc<Mutex<HashSet<FeedUrl>>>,
}

impl InflightCrawls {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn contains(&self, feed_url: &FeedUrl) -> bool {
        self.inner
            .lock()
            .expect("inflight lock is never poisoned")
            .contains(feed_url)
    }

    /// Claims the feed for one crawl. `None` while a claim is outstanding.
    pub(crate) fn try_claim(&self, feed_url: &FeedUrl) -> Option<InflightGuard> {
        let mut set = self.inner.lock().expect("inflight lock is never poisoned");
        set.insert(feed_url.clone()).then(|| InflightGuard {
            set: Arc::clone(&self.inner),
            feed_url: feed_url.clone(),
        })
    }
}

/// Releases the inflight claim when the crawl ends, however it ends.
#[derive(Debug)]
pub(crate) struct InflightGuard {
    set: Arc<Mutex<HashSet<FeedUrl>>>,
    feed_url: FeedUrl,
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        self.set
            .lock()
            .expect("inflight lock is never poisoned")
            .remove(&self.feed_url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inflight_claim_is_exclusive_until_dropped() {
        let inflight = InflightCrawls::new();
        let feed_url = FeedUrl::parse("https://example.com/feed.xml").unwrap();

        let guard = inflight.try_claim(&feed_url).expect("first claim");
        assert!(inflight.try_claim(&feed_url).is_none());

        drop(guard);
        assert!(inflight.try_claim(&feed_url).is_some());
    }
}
