use async_graphql::{
    Context, ID, Json, Object, Result,
    connection::{Connection, Edge},
    dataloader::DataLoader,
};
use synd_domain::{
    labels::Labels,
    subscription::{CrawlPolicy, PollingPolicy, Subscription},
};
use synd_feed::types::Time;
use synd_registry::query::{SubscriptionCursor, Subscriptions};

use super::Feed;
use crate::gql::{RegistryLoader, adaptor::Gql};

#[Object(name = "CrawlPolicy")]
impl Gql<CrawlPolicy> {
    /// Seconds between scheduled crawls, or null when polling is disabled.
    #[expect(
        clippy::unused_async,
        reason = "async-graphql requires an async resolver"
    )]
    async fn interval_seconds(&self) -> Result<Option<i64>> {
        match self.0.polling {
            PollingPolicy::Never => Ok(None),
            PollingPolicy::Every(interval) => {
                let duration = interval.duration();
                if duration.subsec_nanos() != 0 {
                    return Err(async_graphql::Error::new(
                        "Polling interval is not a whole number of seconds",
                    ));
                }
                Ok(Some(i64::try_from(duration.as_secs())?))
            }
        }
    }
}

#[Object(name = "Subscription")]
impl Gql<Subscription> {
    async fn id(&self) -> ID {
        ID(self.0.id.to_string())
    }

    async fn subscribed_at(&self) -> Gql<Time> {
        Gql(self.0.subscribed_at)
    }

    async fn labels(&self) -> Json<&Labels> {
        Json(&self.0.labels)
    }

    async fn crawl_policy(&self) -> Gql<CrawlPolicy> {
        Gql(self.0.crawl_policy)
    }

    async fn feed(&self, cx: &Context<'_>) -> Result<Feed> {
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let (meta, entries) = loader
            .load_one(self.0.feed_id)
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing feed for subscription"))?;
        Ok(Feed {
            meta,
            id: self.0.feed_id,
            subscription: Some(self.clone()),
            entries,
        })
    }
}

impl From<Gql<Subscriptions>> for Connection<String, Gql<Subscription>> {
    fn from(Gql(page): Gql<Subscriptions>) -> Self {
        let mut connection = Self::new(false, page.has_next_page);
        connection.edges.extend(page.nodes.into_iter().map(|node| {
            let cursor = SubscriptionCursor::from(&node).encode();
            Edge::new(cursor, Gql(node))
        }));
        connection
    }
}
