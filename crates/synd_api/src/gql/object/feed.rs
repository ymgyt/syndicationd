use std::sync::Arc;

use async_graphql::{
    Context, Enum, ID, Object, SimpleObject,
    connection::{Connection, ConnectionNameType, Edge, EdgeNameType, EmptyFields},
    dataloader::DataLoader,
};
use synd_domain::{
    feed::{self, Feed},
    subscription::Subscription,
};
use synd_feed::types::{self, FeedUrl};

use super::Entry;
use crate::gql::{RegistryLoader, adaptor::Gql};

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
#[graphql(remote = "synd_domain::feed::FeedType")]
enum FeedType {
    Atom,
    Json,
    Rss0,
    Rss1,
    Rss2,
}

type FeedEntriesConnection =
    Connection<usize, Entry, EmptyFields, EmptyFields, FeedEntryConnectionName, FeedEntryEdgeName>;

#[Object(name = "Feed")]
impl Gql<Feed> {
    /// Feed Id
    async fn id(&self) -> ID {
        ID(self.0.id.to_string())
    }

    /// Feed format
    async fn r#type(&self) -> FeedType {
        self.0.feed_type.into()
    }

    /// Feed title
    async fn title(&self) -> Option<&str> {
        self.0.title.as_ref().map(feed::Title::as_str)
    }

    /// Feed URL
    async fn url(&self) -> FeedUrl {
        self.0.url.clone().into()
    }

    async fn updated_at(&self) -> Option<Gql<types::Time>> {
        self.0.updated_at.map(Gql)
    }

    async fn published_at(&self) -> Option<Gql<types::Time>> {
        self.0.published_at.map(Gql)
    }

    async fn last_modified_at(&self) -> Option<Gql<types::Time>> {
        self.0.last_modified_at().map(Gql)
    }

    /// Feed entries
    async fn entries(
        &self,
        cx: &Context<'_>,
        #[graphql(default = 5)] first: Option<i32>,
    ) -> async_graphql::Result<FeedEntriesConnection> {
        let first = usize::try_from(first.unwrap_or(5)).unwrap_or(0);
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let page = loader
            .load_one((self.0.id, first))
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing feed entries page"))??;
        let feed = Arc::new(self.clone());
        let mut connection = Connection::new(false, page.has_next_page);
        for (index, entry) in page.entries.into_iter().enumerate() {
            let node = Entry {
                feed: Some(Arc::clone(&feed)),
                entry,
            };
            connection.edges.push(Edge::new(index, node));
        }
        Ok(connection)
    }

    async fn authors(&self) -> Vec<Person<'_>> {
        self.0.authors.iter().map(Into::into).collect()
    }

    /// Description of feed
    async fn description(&self) -> Option<&str> {
        self.0.description.as_deref()
    }

    async fn links(&self) -> Vec<Link<'_>> {
        self.0.links.iter().map(Into::into).collect()
    }

    async fn website_url(&self) -> Option<String> {
        self.0.website_url().map(Into::into)
    }

    async fn generator(&self) -> Option<Gql<&feed::Generator>> {
        self.0.generator.as_ref().map(Gql)
    }

    #[expect(
        clippy::unused_async,
        reason = "async-graphql requires an async resolver"
    )]
    async fn subscription(&self) -> async_graphql::Result<Option<Gql<Subscription>>> {
        Err(async_graphql::Error::new(
            "Subscription lookup by feed ID is not implemented",
        ))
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

#[Object(name = "Generator")]
impl Gql<&feed::Generator> {
    async fn content(&self) -> &str {
        &self.0.content
    }

    async fn uri(&self) -> Option<&str> {
        self.0.uri.as_deref()
    }

    async fn version(&self) -> Option<&str> {
        self.0.version.as_deref()
    }
}

#[derive(SimpleObject)]
pub(super) struct Link<'a> {
    href: &'a str,
    rel: Option<&'a str>,
    media_type: Option<&'a str>,
    href_lang: Option<&'a str>,
    title: Option<&'a str>,
    length: Option<u64>,
}

impl<'a> From<&'a feed::Link> for Link<'a> {
    fn from(value: &'a feed::Link) -> Self {
        Self {
            href: &value.href,
            rel: value.rel.as_deref(),
            media_type: value.media_type.as_deref(),
            href_lang: value.href_lang.as_deref(),
            title: value.title.as_deref(),
            length: value.length,
        }
    }
}

impl<'a> From<&'a types::Link> for Link<'a> {
    fn from(value: &'a types::Link) -> Self {
        Self {
            href: value.href(),
            rel: value.rel(),
            media_type: value.media_type(),
            href_lang: value.href_lang(),
            title: value.title(),
            length: value.length(),
        }
    }
}

#[derive(SimpleObject)]
pub(super) struct Person<'a> {
    name: Option<&'a str>,
    uri: Option<&'a str>,
    email: Option<&'a str>,
}

impl<'a> From<&'a feed::Person> for Person<'a> {
    fn from(value: &'a feed::Person) -> Self {
        Self {
            name: value.name.as_deref(),
            uri: value.uri.as_deref(),
            email: value.email.as_deref(),
        }
    }
}

impl<'a> From<&'a types::Person> for Person<'a> {
    fn from(value: &'a types::Person) -> Self {
        Self {
            name: value.name(),
            uri: value.uri(),
            email: value.email(),
        }
    }
}
