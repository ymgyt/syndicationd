use async_graphql::{
    Context, Enum, ID, InputObject, Json, Object, Result, SimpleObject, Union,
    connection::{Connection, Edge},
    dataloader::DataLoader,
};
use synd_domain::{
    labels::Labels,
    subscription::{CrawlPolicy, PollingPolicy, Subscription, SubscriptionId},
};
use synd_feed::types::{Time, TimelineName};
use synd_registry::{
    query::{
        self, Pagination, Sort, SubscriptionCursor, Subscriptions, SubscriptionsQuery,
        TimelineChangesQuery, TimelineEntriesPage, TimelineEntriesQuery, TimelineEntryCursor,
        TimelinesQuery,
    },
    timeline::{self, CelText},
};

use crate::gql::{
    RegistryLoader,
    adaptor::Gql,
    object::{self, Entry},
    registry, subscriber_id,
};

#[Object(name = "CrawlPolicy")]
impl Gql<CrawlPolicy> {
    /// Seconds between scheduled crawls, or null when polling is disabled.
    #[expect(
        clippy::unused_async,
        reason = "async-graphql requires an async resolver"
    )]
    async fn interval_seconds(&self) -> Result<Option<i64>> {
        match self.0.polling {
            PollingPolicy::Never => Ok(None),
            PollingPolicy::Every(interval) => {
                let duration = interval.duration();
                if duration.subsec_nanos() != 0 {
                    return Err(async_graphql::Error::new(
                        "Polling interval is not a whole number of seconds",
                    ));
                }
                Ok(Some(i64::try_from(duration.as_secs())?))
            }
        }
    }
}

#[Object(name = "Subscription")]
impl Gql<Subscription> {
    async fn id(&self) -> ID {
        ID(self.0.id.to_string())
    }

    async fn subscribed_at(&self) -> Gql<Time> {
        Gql(self.0.subscribed_at)
    }

    async fn labels(&self) -> Json<&Labels> {
        Json(&self.0.labels)
    }

    async fn crawl_policy(&self) -> Gql<CrawlPolicy> {
        Gql(self.0.crawl_policy)
    }

    async fn feed(&self, cx: &Context<'_>) -> Result<object::Feed> {
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let (meta, entries) = loader
            .load_one(self.0.feed_id)
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing feed for subscription"))?;
        Ok(object::Feed {
            meta,
            id: self.0.feed_id,
            subscription: Some(self.clone()),
            entries,
        })
    }
}

impl Gql<Subscription> {
    fn connection(page: Subscriptions) -> Connection<String, Self> {
        let mut connection = Connection::new(false, page.has_next_page);
        for subscription in page.nodes {
            let cursor = SubscriptionCursor::from(&subscription).encode();
            connection.edges.push(Edge::new(cursor, Gql(subscription)));
        }
        connection
    }
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
#[graphql(remote = "synd_registry::query::SortDirection")]
enum SortDirection {
    Asc,
    Desc,
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
#[graphql(remote = "synd_registry::query::SubscriptionSortKey")]
enum SubscriptionSortKey {
    SubscribedAt,
}

#[derive(InputObject)]
struct SubscriptionSortInput {
    key: SubscriptionSortKey,
    direction: SortDirection,
}

impl From<SubscriptionSortInput> for Sort<synd_registry::query::SubscriptionSortKey> {
    fn from(input: SubscriptionSortInput) -> Self {
        Self {
            key: input.key.into(),
            direction: input.direction.into(),
        }
    }
}

struct FeedRegistry;

#[Object]
impl FeedRegistry {
    async fn subscription(
        &self,
        cx: &Context<'_>,
        subscription_id: ID,
    ) -> Result<Option<Gql<Subscription>>> {
        let id = subscription_id.parse::<SubscriptionId>()?;
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        Ok(loader.load_one(id).await?.map(Gql))
    }

    async fn subscriptions(
        &self,
        cx: &Context<'_>,
        sort: SubscriptionSortInput,
        after: Option<String>,
        #[graphql(default = 20)] first: Option<i32>,
    ) -> Result<Connection<String, Gql<Subscription>>> {
        let after = after
            .as_deref()
            .map(SubscriptionCursor::decode)
            .transpose()?;
        let registry = registry(cx);
        let page = registry
            .list_subscriptions(SubscriptionsQuery {
                pagination: Pagination {
                    sort: sort.into(),
                    after,
                    first: usize::try_from(first.unwrap_or(20).clamp(0, 100)).unwrap_or(0),
                },
            })
            .await?;
        Ok(Gql::<Subscription>::connection(page))
    }

    async fn timelines(&self, cx: &Context<'_>) -> Result<Vec<Gql<timeline::Timeline>>> {
        let timelines = registry(cx)
            .list_timelines(TimelinesQuery {
                subscriber_id: subscriber_id(cx),
            })
            .await?;
        Ok(timelines.into_iter().map(Gql).collect())
    }

    async fn timeline(
        &self,
        cx: &Context<'_>,
        timeline_id: ID,
    ) -> Result<Option<Gql<timeline::Timeline>>> {
        let timeline = registry(cx).find_timeline(timeline_id.parse()?).await?;
        Ok(timeline.map(Gql))
    }
}

#[Object(name = "Timeline")]
impl Gql<timeline::Timeline> {
    async fn id(&self) -> ID {
        ID(self.0.id.to_string())
    }

    async fn name(&self) -> &TimelineName {
        &self.0.name
    }

    async fn filter_expression(&self) -> &CelText {
        &self.0.filter.expression
    }

    /// Latest committed change when this timeline was read.
    async fn last_seq(&self) -> i64 {
        self.0.last_seq
    }

    async fn entries(
        &self,
        cx: &Context<'_>,
        after: Option<String>,
        #[graphql(default = 20)] first: Option<i32>,
        #[graphql(desc = "Include entries at or after this orderTime.")] since: Option<Gql<Time>>,
        #[graphql(desc = "Include entries before this orderTime.")] until: Option<Gql<Time>>,
    ) -> Result<Connection<String, TimelineEntry>> {
        let query = TimelineEntriesQuery {
            timeline_id: self.0.id,
            after: after
                .as_deref()
                .map(TimelineEntryCursor::decode)
                .transpose()?,
            first: usize::try_from(first.unwrap_or(20).clamp(0, 100)).unwrap_or(0),
            since: since.map(|time| time.0),
            until: until.map(|time| time.0),
        };
        let page = registry(cx).list_timeline_entries(query).await?;
        Ok(Gql(page).into())
    }

    async fn changes(
        &self,
        cx: &Context<'_>,
        since: i64,
        #[graphql(default = 100)] first: Option<i32>,
    ) -> Result<TimelineChanges> {
        let limit = usize::try_from(first.unwrap_or(100).clamp(0, 500)).unwrap_or(0);
        let page = registry(cx)
            .list_timeline_changes(TimelineChangesQuery {
                timeline_id: self.0.id,
                since,
                limit,
            })
            .await?;

        Ok(TimelineChanges {
            changes: page.changes.into_iter().map(Into::into).collect(),
            seq: page.seq,
            has_more: page.has_more,
        })
    }
}

/// Entry as it appears on one timeline: display position and content.
#[derive(SimpleObject)]
struct TimelineEntry {
    /// Display position on the timeline
    order_time: Gql<Time>,
    entry: Entry,
}

impl From<timeline::TimelineEntry> for TimelineEntry {
    fn from(node: timeline::TimelineEntry) -> Self {
        let order_time = Gql(node.entry.order_key().as_datetime());
        Self {
            order_time,
            entry: node.entry.entry().clone().into(),
        }
    }
}

impl From<Gql<TimelineEntriesPage>> for Connection<String, TimelineEntry> {
    fn from(Gql(page): Gql<TimelineEntriesPage>) -> Self {
        let mut connection = Self::new(false, page.has_next_page);
        connection.edges.extend(page.nodes.into_iter().map(|node| {
            let cursor = TimelineEntryCursor::from(&node).encode();
            Edge::new(cursor, TimelineEntry::from(node))
        }));
        connection
    }
}

/// Page of timeline changes for incremental sync, ordered by seq.
#[derive(SimpleObject)]
struct TimelineChanges {
    changes: Vec<TimelineChange>,
    /// Seq the client remembers after applying this page
    seq: i64,
    has_more: bool,
}

#[derive(Union)]
enum TimelineChange {
    Upsert(TimelineChangeUpsert),
    Remove(TimelineChangeRemove),
}

#[derive(SimpleObject)]
struct TimelineChangeUpsert {
    timeline_entry: Box<TimelineEntry>,
}

#[derive(SimpleObject)]
struct TimelineChangeRemove {
    entry_id: String,
}

impl From<query::TimelineChange> for TimelineChange {
    fn from(change: query::TimelineChange) -> Self {
        match change {
            query::TimelineChange::Upsert(node) => Self::Upsert(TimelineChangeUpsert {
                timeline_entry: Box::new(TimelineEntry::from(*node)),
            }),
            query::TimelineChange::Remove { entry_id } => Self::Remove(TimelineChangeRemove {
                entry_id: entry_id.as_str().to_owned(),
            }),
        }
    }
}

pub(crate) struct QueryRoot;

#[Object]
impl QueryRoot {
    async fn feed_registry(&self) -> FeedRegistry {
        FeedRegistry
    }
}
