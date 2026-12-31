use std::num::NonZeroUsize;

use async_graphql::{
    Context, Enum, ID, Object,
    connection::{Connection, ConnectionNameType, Edge, EdgeNameType, EmptyFields},
    dataloader::DataLoader,
};
use synd_domain::{
    feed::{self, Feed, FeedUrl, entry::Entry},
    subscription::Subscription,
};
use synd_feed::types;
use synd_registry::query::{
    EntryCursor, FeedEntries, FeedEntriesCondition, FeedEntriesQuery, Pagination,
};

use crate::gql::{
    RegistryLoader,
    adaptor::Gql,
    loader::SubscriptionByFeedId,
    query::{EntrySortInput, MAX_FIRST},
};

const DEFAULT_FIRST: NonZeroUsize = NonZeroUsize::new(5).unwrap();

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
    String,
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
        ID(self.0.id().to_string())
    }

    /// Feed format
    async fn r#type(&self) -> FeedType {
        self.0.feed_type().into()
    }

    /// Feed title
    async fn title(&self) -> Option<&str> {
        self.0.title().map(feed::Title::as_str)
    }

    /// Feed URL
    async fn url(&self) -> Gql<FeedUrl> {
        Gql(self.0.url().clone())
    }

    async fn updated_at(&self) -> Option<Gql<types::Time>> {
        self.0.updated_at().map(Gql)
    }

    async fn published_at(&self) -> Option<Gql<types::Time>> {
        self.0.published_at().map(Gql)
    }

    async fn last_modified_at(&self) -> Option<Gql<types::Time>> {
        self.0.last_modified_at().map(Gql)
    }

    /// Feed entries
    async fn entries(
        &self,
        cx: &Context<'_>,
        sort: EntrySortInput,
        after: Option<String>,
        #[graphql(default_with = "Some(DEFAULT_FIRST)")] first: Option<NonZeroUsize>,
    ) -> async_graphql::Result<FeedEntriesConnection> {
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let page = loader
            .load_one(FeedEntriesQuery {
                sort: sort.into(),
                pagination: Pagination {
                    after: after.as_deref().map(EntryCursor::decode).transpose()?,
                    first: first.unwrap_or(DEFAULT_FIRST).min(MAX_FIRST),
                },
                condition: FeedEntriesCondition {
                    feed_id: self.0.id(),
                },
            })
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing feed entries page"))??;
        Ok(Gql(page).into())
    }

    async fn authors(&self) -> Vec<Gql<&feed::Person>> {
        self.0.authors().iter().map(Gql).collect()
    }

    /// Description of feed
    async fn description(&self) -> Option<&str> {
        self.0.description()
    }

    async fn links(&self) -> Vec<Gql<&feed::Link>> {
        self.0.links().iter().map(Gql).collect()
    }

    async fn website_url(&self) -> Option<String> {
        self.0.website_url().map(Into::into)
    }

    async fn generator(&self) -> Option<Gql<&feed::Generator>> {
        self.0.generator().map(Gql)
    }

    async fn subscription(
        &self,
        cx: &Context<'_>,
    ) -> async_graphql::Result<Option<Gql<Subscription>>> {
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let key = SubscriptionByFeedId(self.0.id());
        Ok(loader.load_one(key).await?.map(Gql))
    }
}

impl From<Gql<FeedEntries>> for FeedEntriesConnection {
    fn from(Gql(page): Gql<FeedEntries>) -> Self {
        let mut connection = Self::new(false, page.has_next_page);
        connection.edges.extend(page.nodes.into_iter().map(|node| {
            let cursor = EntryCursor::from(&node).encode();
            Edge::new(cursor, Gql(node))
        }));
        connection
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
