use async_graphql::{Context, ID, Object, Result, dataloader::DataLoader};
use domain::feed::{
    self, Feed,
    entry::{Category, Content, Entry},
};
use jiff::Timestamp;

use crate::gql::{RegistryLoader, adaptor::Gql};

#[Object(name = "Entry", rename_fields = "snake_case")]
impl Gql<Entry> {
    async fn id(&self) -> ID {
        ID(self.0.id().to_string())
    }

    /// Identifier supplied by the publisher, such as an Atom ID or RSS GUID.
    async fn original_id(&self) -> Option<ID> {
        self.0.original_id().map(|id| ID::from(id.as_str()))
    }

    async fn feed_id(&self) -> ID {
        ID(self.0.feed_id().to_string())
    }

    async fn feed(&self, cx: &Context<'_>) -> Result<Gql<Feed>> {
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let feed = loader
            .load_one(self.0.feed_id())
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing feed for entry"))?;
        Ok(Gql(feed))
    }

    async fn title(&self) -> Option<&str> {
        self.0.title().map(feed::Title::as_str)
    }

    async fn authors(&self) -> Vec<Gql<&feed::Person>> {
        self.0.authors().iter().map(Gql).collect()
    }

    async fn links(&self) -> Vec<Gql<&feed::Link>> {
        self.0.links().iter().map(Gql).collect()
    }

    async fn categories(&self) -> Vec<Gql<&Category>> {
        self.0.categories().iter().map(Gql).collect()
    }

    async fn summary(&self) -> Option<Gql<&Content>> {
        self.0.summary().map(Gql)
    }

    async fn content(&self) -> Option<Gql<&Content>> {
        self.0.content().map(Gql)
    }

    /// Stable timestamp used to order entries on a timeline.
    async fn order_time(&self) -> Gql<Timestamp> {
        Gql(self.0.order_time())
    }

    async fn updated_at(&self) -> Option<Gql<Timestamp>> {
        self.0.updated_at().map(Gql)
    }

    async fn published_at(&self) -> Option<Gql<Timestamp>> {
        self.0.published_at().map(Gql)
    }

    /// Website where the entry was published.
    async fn website_url(&self) -> Option<&str> {
        self.0.website_url()
    }
}

#[Object(name = "Content", rename_fields = "snake_case")]
impl Gql<&Content> {
    async fn content_type(&self) -> &str {
        &self.0.content_type
    }

    /// Inline data may contain markup or Base64 depending on the media type.
    async fn body(&self) -> Option<&str> {
        self.0.body.as_deref()
    }

    async fn src(&self) -> Option<Gql<&feed::Link>> {
        self.0.src.as_ref().map(Gql)
    }
}

#[Object(name = "EntryCategory")]
impl Gql<&Category> {
    async fn term(&self) -> &str {
        self.0.term()
    }

    async fn scheme(&self) -> Option<&str> {
        self.0.scheme.as_deref()
    }

    async fn label(&self) -> Option<&str> {
        self.0.label.as_deref()
    }
}
