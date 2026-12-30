use std::collections::{HashMap, hash_map::Entry};

use async_graphql::Result;
use synd_feed::types::FeedUrl;
use synd_registry::query::FeedEntriesPage;
use tokio::sync::Mutex;

use crate::dependency::LiveFeedRegistry;

type EntryPages = HashMap<FeedUrl, FeedEntriesPage>;

/// Shares one registry read for feeds on the same feed batch and with the same `first`.
pub(crate) struct SubscriptionFeedEntries {
    urls: Vec<FeedUrl>,
    by_first: Mutex<HashMap<usize, Result<EntryPages>>>,
}

impl SubscriptionFeedEntries {
    pub(super) fn new(urls: Vec<FeedUrl>) -> Self {
        Self {
            urls,
            by_first: Mutex::default(),
        }
    }

    pub(super) async fn page(
        &self,
        registry: &LiveFeedRegistry,
        url: &FeedUrl,
        first: usize,
    ) -> Result<FeedEntriesPage> {
        let mut by_first = self.by_first.lock().await;
        let pages = match by_first.entry(first) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(
                registry
                    .list_feed_entries(&self.urls, first)
                    .await
                    .map_err(|_| async_graphql::Error::new("Failed to load feed entries")),
            ),
        };
        let pages = pages.as_ref().map_err(Clone::clone)?;
        Ok(pages.get(url).cloned().unwrap_or_default())
    }
}
