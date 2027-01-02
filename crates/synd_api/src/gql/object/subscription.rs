use async_graphql::{
    Context, ID, Json, Object, Result,
    connection::{Connection, Edge, OpaqueCursor},
    dataloader::DataLoader,
};
use domain::{
    feed::Feed,
    labels::Labels,
    subscription::{CrawlPolicy, Subscription},
};
use registry::query::{self, SubscriptionCursor};
use stdx::time::Time;

use crate::gql::{RegistryLoader, adaptor::Gql};

#[Object(name = "Subscription", rename_fields = "snake_case")]
impl Gql<Subscription> {
    async fn id(&self) -> ID {
        ID(self.0.id.to_string())
    }

    async fn subscribed_at(&self) -> Gql<Time> {
        Gql(self.0.subscribed_at)
    }

    async fn labels(&self) -> Json<&Labels> {
        Json(&self.0.attrs.labels)
    }

    async fn crawl_policy(&self) -> Json<&CrawlPolicy> {
        Json(&self.0.attrs.crawl_policy)
    }

    async fn feed(&self, cx: &Context<'_>) -> Result<Gql<Feed>> {
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let feed = loader
            .load_one(self.0.feed_id)
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing feed for subscription"))?;
        Ok(Gql(feed))
    }
}

impl From<Gql<query::Connection<Subscription>>>
    for Connection<OpaqueCursor<SubscriptionCursor>, Gql<Subscription>>
{
    fn from(Gql(page): Gql<query::Connection<Subscription>>) -> Self {
        let mut connection = Self::new(false, page.has_next_page);
        connection.edges.extend(page.nodes.into_iter().map(|node| {
            let cursor = OpaqueCursor(SubscriptionCursor::from(&node));
            Edge::new(cursor, Gql(node))
        }));
        connection
    }
}
