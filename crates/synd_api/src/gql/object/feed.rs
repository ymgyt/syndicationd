use async_graphql::{
    Context, Enum, ID, Object,
    connection::{Connection, ConnectionNameType, Edge, EdgeNameType, EmptyFields},
    dataloader::DataLoader,
};
use synd_domain::{
    feed::{self, Feed, entry::Entry},
    subscription::Subscription,
};
use synd_feed::types::{self, FeedUrl};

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

type FeedEntriesConnection = Connection<
    usize,
    Gql<Entry>,
    EmptyFields,
    EmptyFields,
    FeedEntryConnectionName,
    FeedEntryEdgeName,
>;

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
        let mut connection = Connection::new(false, page.has_next_page);
        connection.edges.extend(
            page.entries
                .into_iter()
                .enumerate()
                .map(|(index, entry)| Edge::new(index, Gql(entry))),
        );
        Ok(connection)
    }

    async fn authors(&self) -> Vec<Gql<&feed::Person>> {
        self.0.authors.iter().map(Gql).collect()
    }

    /// Description of feed
    async fn description(&self) -> Option<&str> {
        self.0.description.as_deref()
    }

    async fn links(&self) -> Vec<Gql<&feed::Link>> {
        self.0.links.iter().map(Gql).collect()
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

#[Object(name = "Link")]
impl Gql<&feed::Link> {
    async fn href(&self) -> &str {
        &self.0.href
    }

    async fn rel(&self) -> Option<&str> {
        self.0.rel.as_deref()
    }

    async fn media_type(&self) -> Option<&str> {
        self.0.media_type.as_deref()
    }

    async fn href_lang(&self) -> Option<&str> {
        self.0.href_lang.as_deref()
    }

    async fn title(&self) -> Option<&str> {
        self.0.title.as_deref()
    }

    async fn length(&self) -> Option<u64> {
        self.0.length
    }
}

#[Object(name = "Person")]
impl Gql<&feed::Person> {
    async fn name(&self) -> Option<&str> {
        self.0.name.as_deref()
    }

    async fn uri(&self) -> Option<&str> {
        self.0.uri.as_deref()
    }

    async fn email(&self) -> Option<&str> {
        self.0.email.as_deref()
    }
}
