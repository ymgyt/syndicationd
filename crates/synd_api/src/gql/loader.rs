use std::collections::HashMap;

use async_graphql::{Error, Result, dataloader::Loader};
use synd_domain::{
    feed::{Feed, FeedId},
    subscription::{Subscription, SubscriptionId},
    timeline::{Timeline, TimelineId},
};
use synd_registry::query::{FeedEntriesPage, Subscriptions, SubscriptionsQuery};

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

impl Loader<SubscriptionsQuery> for RegistryLoader {
    type Value = Result<Subscriptions>;
    type Error = Error;

    async fn load(
        &self,
        queries: &[SubscriptionsQuery],
    ) -> Result<HashMap<SubscriptionsQuery, Self::Value>> {
        let mut pages = HashMap::with_capacity(queries.len());
        for &query in queries {
            let page = self
                .0
                .list_subscriptions(query)
                .await
                .map_err(|_| Error::new("Failed to load subscriptions"));
            pages.insert(query, page);
        }
        Ok(pages)
    }
}

/// All timelines share one key because the list has no arguments.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ListTimelines;

impl Loader<ListTimelines> for RegistryLoader {
    type Value = Vec<Timeline>;
    type Error = Error;

    async fn load(&self, _: &[ListTimelines]) -> Result<HashMap<ListTimelines, Self::Value>> {
        let timelines = self
            .0
            .list_timelines()
            .await
            .map_err(|_| Error::new("Failed to load timelines"))?;
        Ok(HashMap::from([(ListTimelines, timelines)]))
    }
}

impl Loader<TimelineId> for RegistryLoader {
    type Value = Timeline;
    type Error = Error;

    async fn load(&self, ids: &[TimelineId]) -> Result<HashMap<TimelineId, Timeline>> {
        self.0
            .batch_get_timelines(ids)
            .await
            .map_err(|_| Error::new("Failed to load timelines"))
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
