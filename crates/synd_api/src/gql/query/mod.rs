use std::num::NonZeroUsize;

use async_graphql::{
    Context, ID, InputObject, Object, Result,
    connection::{Connection, CursorType, OpaqueCursor},
    dataloader::DataLoader,
};
use domain::feed::FeedUrl;
use domain::subscription::Subscription;
use domain::timeline::{Timeline, TimelineId};
use registry::query::{
    Pagination, SubscriptionCursor, SubscriptionsQuery, TimelineCursor, TimelinesQuery,
};
use serde::{Serialize, de::DeserializeOwned};

use crate::gql::{
    RegistryLoader, adaptor::Gql, error::invalid_input, scalar::parse_subscription_id,
};

mod sort;
pub(super) use sort::EntrySortInput;
use sort::{SubscriptionSortInput, TimelineSortInput};

pub(super) const DEFAULT_FIRST: NonZeroUsize = NonZeroUsize::new(20).unwrap();
pub(super) const MAX_FIRST: NonZeroUsize = NonZeroUsize::new(100).unwrap();

pub(super) fn decode_cursor<C: Serialize + DeserializeOwned>(value: &str) -> Result<C> {
    OpaqueCursor::<C>::decode_cursor(value)
        .map(|cursor| cursor.0)
        .map_err(|_| invalid_input("Invalid pagination cursor"))
}

pub(crate) struct QueryRoot;

#[Object(rename_fields = "snake_case", rename_args = "snake_case")]
impl QueryRoot {
    async fn feed_registry(&self) -> FeedRegistry {
        FeedRegistry
    }
}

struct FeedRegistry;

#[derive(InputObject)]
#[graphql(rename_fields = "snake_case")]
struct SubscriptionsCondition {
    /// Match any of up to 500 feed URLs. An empty list matches no subscriptions.
    #[graphql(validator(max_items = 500))]
    feed_urls: Option<Vec<Gql<FeedUrl>>>,
}

impl From<SubscriptionsCondition> for registry::query::SubscriptionsCondition {
    fn from(condition: SubscriptionsCondition) -> Self {
        let urls = condition
            .feed_urls
            .map(|urls| urls.into_iter().map(|Gql(url)| url).collect());
        Self::builder().maybe_feed_urls(urls).build()
    }
}

#[Object(rename_fields = "snake_case", rename_args = "snake_case")]
impl FeedRegistry {
    async fn subscription(
        &self,
        cx: &Context<'_>,
        subscription_id: ID,
    ) -> Result<Option<Gql<Subscription>>> {
        let id = parse_subscription_id(&subscription_id)?;
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        Ok(loader.load_one(id).await?.map(Gql))
    }

    async fn subscriptions(
        &self,
        cx: &Context<'_>,
        condition: Option<SubscriptionsCondition>,
        sort: SubscriptionSortInput,
        after: Option<String>,
        #[graphql(default_with = "Some(DEFAULT_FIRST)")] first: Option<NonZeroUsize>,
    ) -> Result<Connection<OpaqueCursor<SubscriptionCursor>, Gql<Subscription>>> {
        let after = after.as_deref().map(decode_cursor).transpose()?;
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let query = SubscriptionsQuery::builder()
            .sort(sort.into())
            .pagination(Pagination::new(
                after,
                first.unwrap_or(DEFAULT_FIRST).min(MAX_FIRST),
            ))
            .condition(condition.map_or_default(Into::into))
            .build();
        let page = loader
            .load_one(query)
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing subscriptions page"))??;
        Ok(Gql(page).into())
    }

    async fn timelines(
        &self,
        cx: &Context<'_>,
        sort: TimelineSortInput,
        after: Option<String>,
        #[graphql(default_with = "Some(DEFAULT_FIRST)")] first: Option<NonZeroUsize>,
    ) -> Result<Connection<OpaqueCursor<TimelineCursor>, Gql<Timeline>>> {
        let after = after.as_deref().map(decode_cursor).transpose()?;
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let query = TimelinesQuery::builder()
            .sort(sort.into())
            .pagination(Pagination::new(
                after,
                first.unwrap_or(DEFAULT_FIRST).min(MAX_FIRST),
            ))
            .condition(())
            .build();
        let page = loader
            .load_one(query)
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing timelines page"))??;
        Ok(Gql(page).into())
    }

    async fn timeline(&self, cx: &Context<'_>, timeline_id: ID) -> Result<Option<Gql<Timeline>>> {
        let id = timeline_id
            .parse::<TimelineId>()
            .map_err(|_| invalid_input("Invalid timeline ID"))?;
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        Ok(loader.load_one(id).await?.map(Gql))
    }
}
