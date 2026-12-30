use std::{collections::HashMap, sync::Arc};

use async_graphql::{Error, Result, dataloader::Loader};
use synd_domain::{
    feed::FeedId,
    subscription::{Subscription, SubscriptionId},
};
use synd_feed::types::FeedMeta;

use super::feed_entries::SubscriptionFeedEntries;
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
    type Value = (FeedMeta, Arc<SubscriptionFeedEntries>);
    type Error = Error;

    async fn load(&self, ids: &[FeedId]) -> Result<HashMap<FeedId, Self::Value>> {
        // A batch can span subscribers, and registry errors can contain feed URLs.
        let feeds = self
            .0
            .list_feed_metadata(ids)
            .await
            .map_err(|_| Error::new("Failed to load feed metadata"))?;
        let urls = feeds.values().map(|meta| meta.url().clone()).collect();
        let entries = Arc::new(SubscriptionFeedEntries::new(urls));
        Ok(feeds
            .into_iter()
            .map(|(id, meta)| (id, (meta, Arc::clone(&entries))))
            .collect())
    }
}
