use async_graphql::{Context, ID, Object, Result, connection::Connection, dataloader::DataLoader};
use synd_domain::subscription::{Subscription, SubscriptionId};
use synd_registry::{
    query::{Pagination, SubscriptionCursor, SubscriptionsQuery, TimelinesQuery},
    timeline,
};

use crate::gql::{RegistryLoader, adaptor::Gql, registry, subscriber_id};

mod subscription;
use subscription::SubscriptionSortInput;

pub(crate) struct QueryRoot;

#[Object]
impl QueryRoot {
    async fn feed_registry(&self) -> FeedRegistry {
        FeedRegistry
    }
}

struct FeedRegistry;

#[Object]
impl FeedRegistry {
    async fn subscription(
        &self,
        cx: &Context<'_>,
        subscription_id: ID,
    ) -> Result<Option<Gql<Subscription>>> {
        let id = subscription_id.parse::<SubscriptionId>()?;
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        Ok(loader.load_one(id).await?.map(Gql))
    }

    async fn subscriptions(
        &self,
        cx: &Context<'_>,
        sort: SubscriptionSortInput,
        after: Option<String>,
        #[graphql(default = 20)] first: Option<i32>,
    ) -> Result<Connection<String, Gql<Subscription>>> {
        let after = after
            .as_deref()
            .map(SubscriptionCursor::decode)
            .transpose()?;
        let registry = registry(cx);
        let page = registry
            .list_subscriptions(SubscriptionsQuery {
                pagination: Pagination {
                    sort: sort.into(),
                    after,
                    first: usize::try_from(first.unwrap_or(20).clamp(0, 100)).unwrap_or(0),
                },
            })
            .await?;
        Ok(Gql(page).into())
    }

    async fn timelines(&self, cx: &Context<'_>) -> Result<Vec<Gql<timeline::Timeline>>> {
        let timelines = registry(cx)
            .list_timelines(TimelinesQuery {
                subscriber_id: subscriber_id(cx),
            })
            .await?;
        Ok(timelines.into_iter().map(Gql).collect())
    }

    async fn timeline(
        &self,
        cx: &Context<'_>,
        timeline_id: ID,
    ) -> Result<Option<Gql<timeline::Timeline>>> {
        let timeline = registry(cx).find_timeline(timeline_id.parse()?).await?;
        Ok(timeline.map(Gql))
    }
}
