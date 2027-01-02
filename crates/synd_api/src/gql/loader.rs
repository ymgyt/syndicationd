use std::collections::HashMap;

use async_graphql::{Error, Result, dataloader::Loader};
use domain::{
    Entry,
    feed::{Feed, FeedId},
    subscription::{Subscription, SubscriptionId},
    timeline::{Timeline, TimelineId},
};
use registry::FeedRegistry;
use registry::query::{
    Connection, FeedEntriesQuery, SubscriptionsQuery, TimelineEntriesQuery, TimelinesQuery,
};

use crate::gql::error::registry_error;

/// Batches registry lookups shared by the GraphQL schema.
pub(crate) struct RegistryLoader(pub(crate) FeedRegistry);

impl Loader<SubscriptionId> for RegistryLoader {
    type Value = Subscription;
    type Error = Error;

    async fn load(&self, ids: &[SubscriptionId]) -> Result<HashMap<SubscriptionId, Subscription>> {
        self.0
            .batch_get_subscriptions(ids)
            .await
            .map_err(registry_error)
    }
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(super) struct SubscriptionByFeedId(pub(super) FeedId);

impl Loader<SubscriptionByFeedId> for RegistryLoader {
    type Value = Subscription;
    type Error = Error;

    async fn load(
        &self,
        keys: &[SubscriptionByFeedId],
    ) -> Result<HashMap<SubscriptionByFeedId, Subscription>> {
        let ids = keys.iter().map(|key| key.0).collect::<Vec<_>>();
        let subscriptions = self
            .0
            .batch_get_subscriptions_by_feed_id(&ids)
            .await
            .map_err(registry_error)?;
        Ok(subscriptions
            .into_iter()
            .map(|(id, subscription)| (SubscriptionByFeedId(id), subscription))
            .collect())
    }
}

impl Loader<SubscriptionsQuery> for RegistryLoader {
    type Value = Result<Connection<Subscription>>;
    type Error = Error;

    async fn load(
        &self,
        queries: &[SubscriptionsQuery],
    ) -> Result<HashMap<SubscriptionsQuery, Self::Value>> {
        let mut pages = HashMap::with_capacity(queries.len());
        for query in queries {
            let page = self
                .0
                .list_subscriptions(query.clone())
                .await
                .map_err(registry_error);
            pages.insert(query.clone(), page);
        }
        Ok(pages)
    }
}

impl Loader<TimelinesQuery> for RegistryLoader {
    type Value = Result<Connection<Timeline>>;
    type Error = Error;

    async fn load(
        &self,
        queries: &[TimelinesQuery],
    ) -> Result<HashMap<TimelinesQuery, Self::Value>> {
        let mut pages = HashMap::with_capacity(queries.len());
        for query in queries {
            let page = self
                .0
                .list_timelines(query.clone())
                .await
                .map_err(registry_error);
            pages.insert(query.clone(), page);
        }
        Ok(pages)
    }
}

impl Loader<TimelineId> for RegistryLoader {
    type Value = Timeline;
    type Error = Error;

    async fn load(&self, ids: &[TimelineId]) -> Result<HashMap<TimelineId, Timeline>> {
        self.0
            .batch_get_timelines(ids)
            .await
            .map_err(registry_error)
    }
}

impl Loader<TimelineEntriesQuery> for RegistryLoader {
    type Value = Result<Connection<Entry>>;
    type Error = Error;

    async fn load(
        &self,
        queries: &[TimelineEntriesQuery],
    ) -> Result<HashMap<TimelineEntriesQuery, Self::Value>> {
        let mut pages = HashMap::with_capacity(queries.len());
        for &query in queries {
            let page = self
                .0
                .list_timeline_entries(query)
                .await
                .map_err(registry_error);
            pages.insert(query, page);
        }
        Ok(pages)
    }
}

impl Loader<FeedId> for RegistryLoader {
    type Value = Feed;
    type Error = Error;

    async fn load(&self, ids: &[FeedId]) -> Result<HashMap<FeedId, Feed>> {
        self.0.batch_get_feeds(ids).await.map_err(registry_error)
    }
}

impl Loader<FeedEntriesQuery> for RegistryLoader {
    // A failed read must not fail unrelated feeds in the same batch.
    type Value = Result<Connection<Entry>>;
    type Error = Error;

    async fn load(
        &self,
        queries: &[FeedEntriesQuery],
    ) -> Result<HashMap<FeedEntriesQuery, Self::Value>> {
        let mut pages = HashMap::with_capacity(queries.len());
        for &query in queries {
            let page = self
                .0
                .list_feed_entries(query)
                .await
                .map_err(registry_error);
            pages.insert(query, page);
        }
        Ok(pages)
    }
}
