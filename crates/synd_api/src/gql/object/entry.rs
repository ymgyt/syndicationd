use std::{collections::BTreeMap, sync::Arc};

use async_graphql::{ID, Json, Object};
use serde_json::Value;
use synd_domain::feed::Feed;
use synd_feed::{
    entry::{self, Entry as SyndFeedEntry},
    types,
};
use synd_support::html::HtmlConverter;

use super::{
    excerpt::EntryExcerpt,
    feed::{Link, Person},
};
use crate::gql::adaptor::Gql;

pub(super) struct Entry {
    pub(super) feed: Option<Arc<Gql<Feed>>>,
    pub(super) entry: SyndFeedEntry,
}

const DEFAULT_EXCERPT_WIDTH: usize = 200;

#[Object]
impl Entry {
    /// Entry id
    async fn id(&self) -> ID {
        self.entry.id().as_str().into()
    }

    /// Feed of this entry
    #[expect(
        clippy::unused_async,
        reason = "async-graphql requires an async resolver"
    )]
    async fn feed(&self) -> async_graphql::Result<&Gql<Feed>> {
        // TODO: Resolve the timeline entry feed by FeedId.
        self.feed.as_deref().ok_or_else(|| {
            async_graphql::Error::new("Timeline entry feed lookup is not implemented")
        })
    }
    /// Entry title
    async fn title(&self) -> Option<&str> {
        self.entry.title().map(types::Text::content)
    }

    /// Entry title with its declared media type and source.
    async fn title_text(&self) -> Option<Gql<&types::Text>> {
        self.entry.title().map(Gql)
    }

    async fn authors(&self) -> Vec<Person<'_>> {
        self.entry.authors().iter().map(Into::into).collect()
    }

    async fn links(&self) -> Vec<Link<'_>> {
        self.entry.links().iter().map(Into::into).collect()
    }

    async fn categories(&self) -> Vec<Gql<&entry::EntryCategory>> {
        self.entry.categories().iter().map(Gql).collect()
    }

    async fn labels(&self) -> Json<&BTreeMap<String, Value>> {
        Json(self.entry.labels())
    }

    /// Summary supplied by the feed.
    async fn feed_summary(&self) -> Option<Gql<&types::Text>> {
        self.entry.summary().map(Gql)
    }

    async fn content(&self) -> Option<Gql<&entry::Content>> {
        self.entry.content().map(Gql)
    }

    /// Time at which the entry was last modified
    async fn updated(&self) -> Option<Gql<types::Time>> {
        self.entry.updated().map(Gql)
    }

    /// The time at which the entry published
    async fn published(&self) -> Option<Gql<types::Time>> {
        self.entry.published().map(Gql)
    }

    /// Plain-text excerpt from the feed summary or, if absent, the inline content.
    #[expect(
        clippy::unused_async,
        reason = "async-graphql requires an async resolver"
    )]
    async fn excerpt(
        &self,
        cx: &async_graphql::Context<'_>,
        #[graphql(
            desc = "Maximum Unicode display width of the entire excerpt, from 0 to 1000.",
            default_with = "Some(DEFAULT_EXCERPT_WIDTH)",
            validator(maximum = 1000)
        )]
        max_unicode_width: Option<usize>,
    ) -> async_graphql::Result<Option<EntryExcerpt>> {
        let converter = cx.data::<Arc<dyn HtmlConverter>>()?;
        EntryExcerpt::from_entry(
            &self.entry,
            max_unicode_width.unwrap_or(DEFAULT_EXCERPT_WIDTH),
            converter.as_ref(),
        )
        .map_err(async_graphql::Error::new_with_source)
    }

    /// Link to websiteurl at which this entry is published
    async fn website_url(&self) -> Option<&str> {
        self.entry.website_url()
    }
}

impl From<SyndFeedEntry> for Entry {
    fn from(entry: SyndFeedEntry) -> Self {
        Self { feed: None, entry }
    }
}

#[Object(name = "EntryCategory")]
impl Gql<&entry::EntryCategory> {
    async fn term(&self) -> &str {
        &self.0.term
    }

    async fn scheme(&self) -> Option<&str> {
        self.0.scheme.as_deref()
    }

    async fn label(&self) -> Option<&str> {
        self.0.label.as_deref()
    }
}

// Text and metadata supplied by the feed for a title or summary.
#[Object(name = "Text")]
impl Gql<&types::Text> {
    async fn content(&self) -> &str {
        self.0.content()
    }

    async fn content_type(&self) -> &str {
        self.0.content_type()
    }

    async fn src(&self) -> Option<&str> {
        self.0.src()
    }
}

// Inline or externally referenced entry content declared by the feed.
#[Object(name = "Content")]
impl Gql<&entry::Content> {
    async fn body(&self) -> Option<&str> {
        self.0.body()
    }

    async fn content_type(&self) -> &str {
        self.0.content_type()
    }

    async fn length(&self) -> Option<u64> {
        self.0.length()
    }

    async fn src(&self) -> Option<Link<'_>> {
        self.0.src().map(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use async_graphql::{EmptyMutation, EmptySubscription, Schema, value};
    use synd_feed::{feed::service::FeedService, types::FeedUrl};

    use super::Entry;

    #[tokio::test]
    async fn external_content_keeps_its_reference_and_has_no_inline_body() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry>
                <id>urn:entry:external</id><title>Example</title><summary>Feed summary</summary>
                <content type="text/html" src="https://example.com/body"/>
            </entry></feed>"#;
        let url = FeedUrl::parse("https://example.com/feed").unwrap();
        let feed = FeedService::parse_feed(url, xml.as_bytes()).unwrap();
        let entry = Entry::from(feed.entries().next().unwrap().clone());
        let response = Schema::build(entry, EmptyMutation, EmptySubscription)
            .finish()
            .execute(
                "{
                    title
                    titleText { content contentType src }
                    feedSummary { content contentType src }
                    content { body contentType length src { href } }
                }",
            )
            .await
            .into_result()
            .unwrap();
        assert_eq!(
            response.data,
            value!({
                "title": "Example",
                "titleText": { "content": "Example", "contentType": "text/plain", "src": null },
                "feedSummary": { "content": "Feed summary", "contentType": "text/plain", "src": null },
                "content": {
                    "body": null,
                    "contentType": "text/html",
                    "length": null,
                    "src": { "href": "https://example.com/body" }
                }
            })
        );
    }
}
