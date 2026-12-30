use std::collections::HashMap;

use async_graphql::{Error, Result, dataloader::Loader};
use synd_domain::{
    feed::{Feed, FeedId},
    subscription::{Subscription, SubscriptionId},
};
use synd_registry::query::FeedEntriesPage;

use crate::dependency::LiveFeedRegistry;

/// Batches registry lookups shared by the GraphQL schema.
pub(crate) struct RegistryLoader(pub(crate) LiveFeedRegistry);

impl Loader<SubscriptionId> for RegistryLoader {
    type Value = Subscription;
    type Error = Error;

    async fn load(&self, ids: &[SubscriptionId]) -> Result<HashMap<SubscriptionId, Subscription>> {
        self.0
            .batch_get_subscriptions(ids)
            .await
            .map_err(|_| Error::new("Failed to load subscriptions"))
    }
}

impl Loader<FeedId> for RegistryLoader {
    type Value = Feed;
    type Error = Error;

    async fn load(&self, ids: &[FeedId]) -> Result<HashMap<FeedId, Feed>> {
        self.0
            .batch_get_feeds(ids)
            .await
            .map_err(|_| Error::new("Failed to load feeds"))
    }
}

impl Loader<(FeedId, usize)> for RegistryLoader {
    // A failed read must not fail unrelated feeds in the same batch.
    type Value = Result<FeedEntriesPage>;
    type Error = Error;

    async fn load(
        &self,
        keys: &[(FeedId, usize)],
    ) -> Result<HashMap<(FeedId, usize), Self::Value>> {
        let mut pages = HashMap::with_capacity(keys.len());
        for &(feed_id, first) in keys {
            let page = self
                .0
                .list_feed_entries(feed_id, first)
                .await
                .map_err(|_| Error::new("Failed to load feed entries"));
            pages.insert((feed_id, first), page);
        }
        Ok(pages)
    }
}
