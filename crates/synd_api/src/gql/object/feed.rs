use std::sync::Arc;

use async_graphql::{
    Context, ID, Object,
    connection::{Connection, ConnectionNameType, Edge, EdgeNameType, EmptyFields},
};
use synd_domain::{feed::FeedId, subscription::Subscription};
use synd_feed::types::{self, FeedType, FeedUrl};

use super::Entry;
use crate::gql::{adaptor::Gql, feed_entries::SubscriptionFeedEntries, registry};

#[derive(Clone)]
pub(super) struct Feed {
    pub(super) id: FeedId,
    pub(super) meta: types::FeedMeta,
    pub(super) entries: Arc<SubscriptionFeedEntries>,
    pub(super) subscription: Option<Gql<Subscription>>,
}

type FeedEntriesConnection =
    Connection<usize, Entry, EmptyFields, EmptyFields, FeedEntryConnectionName, FeedEntryEdgeName>;

#[Object]
impl Feed {
    /// Feed Id
    async fn id(&self) -> ID {
        ID(self.id.to_string())
    }

    /// Feed format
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
    async fn updated_at(&self) -> Option<Gql<types::Time>> {
        self.meta.updated().map(Gql)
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

    async fn authors(&self) -> Vec<Gql<&types::Person>> {
        self.meta.authors().iter().map(Gql).collect()
    }

    /// Description of feed
    async fn description(&self) -> Option<&str> {
        self.meta.description().map(synd_feed::types::Text::content)
    }

    async fn links(&self) -> Vec<Gql<&types::Link>> {
        self.meta.links().iter().map(Gql).collect()
    }

    async fn website_url(&self) -> Option<&str> {
        self.meta.website_url()
    }

    async fn generator(&self) -> Option<Gql<&types::Generator>> {
        self.meta.generator().map(Gql)
    }

    async fn subscription(&self) -> Option<&Gql<Subscription>> {
        self.subscription.as_ref()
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

#[Object(name = "Generator")]
impl Gql<&types::Generator> {
    async fn content(&self) -> &str {
        self.0.content()
    }

    async fn uri(&self) -> Option<&str> {
        self.0.uri()
    }

    async fn version(&self) -> Option<&str> {
        self.0.version()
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
