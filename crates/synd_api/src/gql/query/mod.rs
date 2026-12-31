use std::num::NonZeroUsize;

use async_graphql::{Context, ID, Object, Result, connection::Connection, dataloader::DataLoader};
use synd_domain::subscription::{Subscription, SubscriptionId};
use synd_domain::timeline::{Timeline, TimelineId};
use synd_registry::query::{Pagination, SubscriptionCursor, SubscriptionsQuery};

use crate::gql::{RegistryLoader, adaptor::Gql, loader::ListTimelines};

mod sort;
pub(super) use sort::EntrySortInput;
use sort::SubscriptionSortInput;

pub(super) const DEFAULT_FIRST: NonZeroUsize = NonZeroUsize::new(20).unwrap();
pub(super) const MAX_FIRST: NonZeroUsize = NonZeroUsize::new(100).unwrap();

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
        #[graphql(default_with = "Some(DEFAULT_FIRST)")] first: Option<NonZeroUsize>,
    ) -> Result<Connection<String, Gql<Subscription>>> {
        let after = after
            .as_deref()
            .map(SubscriptionCursor::decode)
            .transpose()?;
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let page = loader
            .load_one(SubscriptionsQuery {
                sort: sort.into(),
                pagination: Pagination {
                    after,
                    first: first.unwrap_or(DEFAULT_FIRST).min(MAX_FIRST),
                },
                condition: (),
            })
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing subscriptions page"))??;
        Ok(Gql(page).into())
    }

    async fn timelines(&self, cx: &Context<'_>) -> Result<Vec<Gql<Timeline>>> {
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let timelines = loader
            .load_one(ListTimelines)
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing timelines list"))?;
        Ok(timelines.into_iter().map(Gql).collect())
    }

    async fn timeline(&self, cx: &Context<'_>, timeline_id: ID) -> Result<Option<Gql<Timeline>>> {
        let id = timeline_id.parse::<TimelineId>()?;
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        Ok(loader.load_one(id).await?.map(Gql))
    }
}
