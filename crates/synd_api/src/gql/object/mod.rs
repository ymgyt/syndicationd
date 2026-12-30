use std::{collections::BTreeMap, sync::Arc};

use async_graphql::{
    Context, ID, Json, Object,
    connection::{Connection, ConnectionNameType, Edge, EdgeNameType, EmptyFields},
};
use serde_json::Value;
use synd_feed::{
    entry::{self, Entry as SyndFeedEntry},
    types::{self, FeedType, FeedUrl, SubscriptionLabels},
};
use synd_registry::query::SubscribedEntry;
use synd_support::html::HtmlConverter;

use crate::gql::{adaptor::Gql, feed_entries::SubscriptionFeedEntries, registry, scalar};

use self::{excerpt::EntryExcerpt, id::FeedIdV1};

mod excerpt;
pub mod id;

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

#[Object(name = "Link")]
impl Gql<&types::Link> {
    async fn href(&self) -> &str {
        self.0.href()
    }

    async fn rel(&self) -> Option<&str> {
        self.0.rel()
    }

    async fn media_type(&self) -> Option<&str> {
        self.0.media_type()
    }

    async fn href_lang(&self) -> Option<&str> {
        self.0.href_lang()
    }

    async fn title(&self) -> Option<&str> {
        self.0.title()
    }

    async fn length(&self) -> Option<u64> {
        self.0.length()
    }
}

#[Object(name = "Person")]
impl Gql<&types::Person> {
    async fn name(&self) -> Option<&str> {
        self.0.name()
    }

    async fn uri(&self) -> Option<&str> {
        self.0.uri()
    }

    async fn email(&self) -> Option<&str> {
        self.0.email()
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

    async fn src(&self) -> Option<Gql<&types::Link>> {
        self.0.src().map(Gql)
    }
}

pub(crate) struct Entry {
    feed: Arc<FeedMeta>,
    entry: SyndFeedEntry,
}

const DEFAULT_EXCERPT_WIDTH: usize = 200;

#[Object]
impl Entry {
    /// Entry id
    async fn id(&self) -> ID {
        self.entry.id().as_str().into()
    }

    /// Feed of this entry
    async fn feed(&self) -> &FeedMeta {
        &self.feed
    }
    /// Entry title
    async fn title(&self) -> Option<&str> {
        self.entry.title().map(types::Text::content)
    }

    /// Entry title with its declared media type and source.
    async fn title_text(&self) -> Option<Gql<&types::Text>> {
        self.entry.title().map(Gql)
    }

    async fn authors(&self) -> Vec<Gql<&types::Person>> {
        self.entry.authors().iter().map(Gql).collect()
    }

    async fn links(&self) -> Vec<Gql<&types::Link>> {
        self.entry.links().iter().map(Gql).collect()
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
    async fn updated(&self) -> Option<scalar::Rfc3339Time> {
        self.entry.updated().map(Into::into)
    }

    /// The time at which the entry published
    async fn published(&self) -> Option<scalar::Rfc3339Time> {
        self.entry.published().map(Into::into)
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
        self.entry.website_url(self.feed.meta.r#type())
    }
}

impl From<SubscribedEntry> for Entry {
    fn from(node: SubscribedEntry) -> Self {
        Self {
            feed: Arc::new(FeedMeta {
                meta: node.feed_meta,
                subscription_labels: node.subscription_labels,
            }),
            entry: node.entry,
        }
    }
}

pub(super) struct Feed<'a> {
    pub(super) meta: types::FeedMeta,
    pub(super) entries: &'a SubscriptionFeedEntries,
    pub(super) subscription_labels: &'a SubscriptionLabels,
}

type FeedEntriesConnection =
    Connection<usize, Entry, EmptyFields, EmptyFields, FeedEntryConnectionName, FeedEntryEdgeName>;

#[Object]
impl Feed<'_> {
    /// Feed Id
    async fn id(&self) -> ID {
        FeedIdV1::new(self.meta.url()).into()
    }

    /// Undering feed specification
    async fn r#type(&self) -> FeedType {
        self.meta.r#type()
    }

    /// Feed title
    async fn title(&self) -> Option<&str> {
        self.meta.title().map(synd_feed::types::Text::content)
    }

    /// Feed URL
    async fn url(&self) -> &FeedUrl {
        self.meta.url()
    }

    /// The time at which the feed was last modified
    async fn updated(&self) -> Option<scalar::Rfc3339Time> {
        self.meta.updated().map(Into::into)
    }

    /// Feed entries
    async fn entries(
        &self,
        cx: &Context<'_>,
        #[graphql(default = 5)] first: Option<i32>,
    ) -> async_graphql::Result<FeedEntriesConnection> {
        let first = usize::try_from(first.unwrap_or(5)).unwrap_or(0);
        let page = self
            .entries
            .page(registry(cx), self.meta.url(), first)
            .await?;
        let feed = Arc::new(FeedMeta {
            meta: self.meta.clone(),
            subscription_labels: self.subscription_labels.clone(),
        });
        let mut connection = Connection::new(false, page.has_next_page);
        for (index, entry) in page.entries.into_iter().enumerate() {
            let node = Entry {
                feed: Arc::clone(&feed),
                entry,
            };
            connection.edges.push(Edge::new(index, node));
        }
        Ok(connection)
    }

    /// Feed author names
    async fn authors(&self) -> Connection<usize, String> {
        let mut c = Connection::new(false, false);
        c.edges.extend(
            self.meta
                .authors()
                .iter()
                .enumerate()
                .filter_map(|(idx, author)| {
                    author.name().map(|name| Edge::new(idx, name.to_owned()))
                }),
        );

        c
    }

    /// Description of feed
    async fn description(&self) -> Option<&str> {
        self.meta.description().map(synd_feed::types::Text::content)
    }

    async fn links(&self) -> Connection<usize, Gql<&types::Link>> {
        let mut c = Connection::new(false, false);
        c.edges.extend(
            self.meta
                .links()
                .iter()
                .map(Gql)
                .enumerate()
                .map(|(idx, link)| Edge::new(idx, link)),
        );

        c
    }

    async fn website_url(&self) -> Option<&str> {
        self.meta.website_url()
    }

    async fn generator(&self) -> Option<&str> {
        self.meta
            .generator()
            .map(synd_feed::types::Generator::content)
    }

    /// Labels this subscriber assigned to the feed.
    async fn labels(&self) -> Json<&SubscriptionLabels> {
        Json(self.subscription_labels)
    }
}

pub struct FeedEntryConnectionName;

impl ConnectionNameType for FeedEntryConnectionName {
    fn type_name<T: async_graphql::OutputType>() -> String {
        "FeedEntryConnection".into()
    }
}

pub struct FeedEntryEdgeName;

impl EdgeNameType for FeedEntryEdgeName {
    fn type_name<T: async_graphql::OutputType>() -> String {
        "FeedEntryEdge".into()
    }
}

struct FeedMeta {
    meta: types::FeedMeta,
    subscription_labels: SubscriptionLabels,
}

#[Object]
impl FeedMeta {
    /// Title of the feed
    async fn title(&self) -> Option<&str> {
        self.meta.title().map(types::Text::content)
    }

    /// Url of the feed
    async fn url(&self) -> &FeedUrl {
        self.meta.url()
    }

    /// Labels this subscriber assigned to the feed.
    async fn labels(&self) -> Json<&SubscriptionLabels> {
        Json(&self.subscription_labels)
    }
}

#[cfg(test)]
mod tests {
    use async_graphql::{EmptyMutation, EmptySubscription, Schema, value};
    use synd_feed::{
        feed::service::FeedService,
        types::{FeedUrl, SubscriptionLabels},
    };
    use synd_registry::query::SubscribedEntry;

    use super::Entry;

    #[tokio::test]
    async fn external_content_keeps_its_reference_and_has_no_inline_body() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry>
                <id>urn:entry:external</id><title>Example</title><summary>Feed summary</summary>
                <content type="text/html" src="https://example.com/body"/>
            </entry></feed>"#;
        let url = FeedUrl::parse("https://example.com/feed").unwrap();
        let feed = FeedService::parse_feed(url, xml.as_bytes()).unwrap();
        let entry = Entry::from(SubscribedEntry {
            entry: feed.entries().next().unwrap().clone(),
            feed_meta: feed.meta().clone(),
            subscription_labels: SubscriptionLabels::default(),
        });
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
