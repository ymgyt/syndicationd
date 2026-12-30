use std::sync::Arc;

use async_graphql::{Context, ID, Object, Result, dataloader::DataLoader};
use synd_domain::feed::{
    self, Feed,
    entry::{Category, Entry},
};
use synd_feed::types::Time;
use synd_support::html::HtmlConverter;

use super::excerpt::EntryExcerpt;
use crate::gql::{RegistryLoader, adaptor::Gql};

const DEFAULT_EXCERPT_WIDTH: usize = 200;

#[Object(name = "Entry")]
impl Gql<Entry> {
    async fn id(&self) -> ID {
        ID(self.0.id().to_string())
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

    /// Summary supplied by the feed, as plain text.
    async fn feed_summary(&self) -> Option<&str> {
        self.0.summary()
    }

    /// Inline content as plain text.
    async fn content(&self) -> Option<&str> {
        self.0.content()
    }

    /// Stable timestamp used to order entries on a timeline.
    async fn order_time(&self) -> Gql<Time> {
        Gql(self.0.order_time())
    }

    async fn updated_at(&self) -> Option<Gql<Time>> {
        self.0.updated_at().map(Gql)
    }

    async fn published_at(&self) -> Option<Gql<Time>> {
        self.0.published_at().map(Gql)
    }

    /// Plain-text excerpt from the feed summary or, if absent, the inline content.
    #[expect(
        clippy::unused_async,
        reason = "async-graphql requires an async resolver"
    )]
    async fn excerpt(
        &self,
        cx: &Context<'_>,
        #[graphql(
            desc = "Maximum Unicode display width of the entire excerpt, from 0 to 1000.",
            default_with = "Some(DEFAULT_EXCERPT_WIDTH)",
            validator(maximum = 1000)
        )]
        max_unicode_width: Option<usize>,
    ) -> Result<Option<EntryExcerpt>> {
        let converter = cx.data::<Arc<dyn HtmlConverter>>()?;
        EntryExcerpt::from_entry(
            &self.0,
            max_unicode_width.unwrap_or(DEFAULT_EXCERPT_WIDTH),
            converter.as_ref(),
        )
        .map_err(async_graphql::Error::new_with_source)
    }

    /// Website where the entry was published.
    async fn website_url(&self) -> Option<&str> {
        self.0.website_url()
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
