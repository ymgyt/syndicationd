use std::sync::Arc;

use async_graphql::{
    Context, Enum, ID, InputObject, Json, Object, Result, SimpleObject, Union,
    connection::{Connection, Edge},
    dataloader::DataLoader,
};
use synd_feed::types::{FeedUrl, SubscriptionLabels, TimelineName};
use synd_registry::{
    Subscription as RegistrySubscription, SubscriptionKey,
    crawl::policy::{CrawlPolicy as RegistryCrawlPolicy, PollingPolicy as RegistryPollingPolicy},
    query::{
        Pagination, Sort, SubscriptionCursor, Subscriptions, SubscriptionsQuery,
        TimelineChange as RegistryTimelineChange, TimelineChangesQuery, TimelineEntriesPage,
        TimelineEntriesQuery, TimelineEntry as RegistryTimelineEntry, TimelineEntryCursor,
        TimelinesQuery,
    },
    timeline::{self, CelText},
};

use crate::gql::{
    FeedLoader,
    adaptor::Gql,
    feed_entries::SubscriptionFeedEntries,
    object::{self, Entry},
    registry,
    scalar::Rfc3339Time,
    subscriber_id,
};

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
enum PollingPolicyKind {
    Manual,
    Interval,
}

#[derive(SimpleObject)]
struct PollingPolicy {
    kind: PollingPolicyKind,
    interval_seconds: Option<i64>,
}

impl From<RegistryPollingPolicy> for PollingPolicy {
    fn from(value: RegistryPollingPolicy) -> Self {
        match value {
            RegistryPollingPolicy::Manual => Self {
                kind: PollingPolicyKind::Manual,
                interval_seconds: None,
            },
            RegistryPollingPolicy::Interval { interval } => Self {
                kind: PollingPolicyKind::Interval,
                interval_seconds: Some(i64::try_from(interval.as_secs()).unwrap_or(i64::MAX)),
            },
        }
    }
}

#[derive(SimpleObject)]
struct CrawlPolicy {
    polling: PollingPolicy,
}

impl From<RegistryCrawlPolicy> for CrawlPolicy {
    fn from(value: RegistryCrawlPolicy) -> Self {
        Self {
            polling: value.polling.into(),
        }
    }
}

struct SubscribedFeed {
    subscription: RegistrySubscription,
    entries: Arc<SubscriptionFeedEntries>,
}

#[Object]
impl SubscribedFeed {
    async fn url(&self) -> &FeedUrl {
        &self.subscription.feed_url
    }

    async fn labels(&self) -> Json<&SubscriptionLabels> {
        Json(&self.subscription.labels)
    }

    async fn crawl_policy(&self) -> CrawlPolicy {
        self.subscription.crawl_policy.into()
    }

    async fn feed(&self, cx: &Context<'_>) -> Result<Option<object::Feed<'_>>> {
        let loader = cx.data::<DataLoader<FeedLoader>>()?;
        let meta = loader.load_one(self.subscription.feed_url.clone()).await?;
        Ok(meta.map(|meta| object::Feed {
            meta,
            subscription_labels: &self.subscription.labels,
            entries: &self.entries,
        }))
    }
}

impl From<RegistrySubscription> for SubscribedFeed {
    fn from(subscription: RegistrySubscription) -> Self {
        let entries = Arc::new(SubscriptionFeedEntries::new(vec![
            subscription.feed_url.clone(),
        ]));
        Self {
            subscription,
            entries,
        }
    }
}

impl SubscribedFeed {
    fn connection(page: Subscriptions) -> Connection<String, Self> {
        let urls = page
            .nodes
            .iter()
            .map(|node| node.feed_url.clone())
            .collect::<Vec<_>>();
        let entries = Arc::new(SubscriptionFeedEntries::new(urls));
        let mut connection = Connection::new(false, page.has_next_page);
        for subscription in page.nodes {
            let cursor = SubscriptionCursor::from(&subscription).encode();
            let node = Self {
                subscription,
                entries: Arc::clone(&entries),
            };
            connection.edges.push(Edge::new(cursor, node));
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
    async fn subscription(&self, cx: &Context<'_>, url: FeedUrl) -> Result<Option<SubscribedFeed>> {
        let key = SubscriptionKey::new(subscriber_id(cx), url);
        Ok(registry(cx)
            .get_subscription(&key)
            .await?
            .map(SubscribedFeed::from))
    }

    async fn subscriptions(
        &self,
        cx: &Context<'_>,
        sort: SubscriptionSortInput,
        after: Option<String>,
        #[graphql(default = 20)] first: Option<i32>,
    ) -> Result<Connection<String, SubscribedFeed>> {
        let after = after
            .as_deref()
            .map(SubscriptionCursor::decode)
            .transpose()?;
        let registry = registry(cx);
        let page = registry
            .list_subscriptions(SubscriptionsQuery {
                subscriber_id: subscriber_id(cx),
                pagination: Pagination {
                    sort: sort.into(),
                    after,
                    first: usize::try_from(first.unwrap_or(20).clamp(0, 100)).unwrap_or(0),
                },
            })
            .await?;
        Ok(SubscribedFeed::connection(page))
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
        #[graphql(desc = "Include entries at or after this orderTime.")] since: Option<Rfc3339Time>,
        #[graphql(desc = "Include entries before this orderTime.")] until: Option<Rfc3339Time>,
    ) -> Result<Connection<String, TimelineEntry>> {
        let query = TimelineEntriesQuery {
            timeline_id: self.0.id,
            after: after
                .as_deref()
                .map(TimelineEntryCursor::decode)
                .transpose()?,
            first: usize::try_from(first.unwrap_or(20).clamp(0, 100)).unwrap_or(0),
            since: since.map(Into::into),
            until: until.map(Into::into),
        };
        let page = registry(cx).list_timeline_entries(query).await?;
        Ok(TimelineEntriesGraphqlPage(page).into())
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
    order_time: Rfc3339Time,
    entry: Entry,
}

impl From<RegistryTimelineEntry> for TimelineEntry {
    fn from(node: RegistryTimelineEntry) -> Self {
        let order_time = node.cursor.order_time().into();
        Self {
            order_time,
            entry: node.subscribed_entry.into(),
        }
    }
}

/// Registry timeline page at the GraphQL connection boundary.
struct TimelineEntriesGraphqlPage(TimelineEntriesPage);

impl From<TimelineEntriesGraphqlPage> for Connection<String, TimelineEntry> {
    fn from(page: TimelineEntriesGraphqlPage) -> Self {
        let page = page.0;
        let mut connection = Self::new(false, page.has_next_page);
        connection.edges.extend(page.nodes.into_iter().map(|node| {
            let cursor = node.cursor.encode();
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

impl From<RegistryTimelineChange> for TimelineChange {
    fn from(change: RegistryTimelineChange) -> Self {
        match change {
            RegistryTimelineChange::Upsert(node) => Self::Upsert(TimelineChangeUpsert {
                timeline_entry: Box::new(TimelineEntry::from(*node)),
            }),
            RegistryTimelineChange::Remove { entry_id } => Self::Remove(TimelineChangeRemove {
                entry_id: entry_id.as_str().to_owned(),
            }),
        }
    }
}

pub(crate) struct Query;

#[Object]
impl Query {
    async fn feed_registry(&self) -> FeedRegistry {
        FeedRegistry
    }
}
