use std::num::NonZeroUsize;

use async_graphql::{
    Context, ID, Object, Result, SimpleObject, Union,
    connection::{Connection, Edge, OpaqueCursor},
    dataloader::DataLoader,
};
use domain::feed::entry::Entry;
use domain::timeline::{Timeline, TimelineFilter, TimelineName};
use registry::query::{
    self, EntryCursor, Pagination, TimelineCursor, TimelineEntriesCondition, TimelineEntriesQuery,
    TimelineEntryChangesQuery,
};
use stdx::time::Time;

use crate::gql::{
    RegistryLoader,
    adaptor::Gql,
    error::registry_error,
    query::{DEFAULT_FIRST, EntrySortInput, MAX_FIRST, decode_cursor},
    registry,
};

#[Object(name = "TimelineFilter")]
impl Gql<&TimelineFilter> {
    async fn expression(&self) -> &str {
        self.0.expression().as_str()
    }
}

#[Object(name = "Timeline", rename_fields = "snake_case")]
impl Gql<Timeline> {
    async fn id(&self) -> ID {
        ID(self.0.id().to_string())
    }

    async fn name(&self) -> Gql<TimelineName> {
        Gql(self.0.attrs().name.clone())
    }

    async fn filter(&self) -> Gql<&TimelineFilter> {
        Gql(&self.0.attrs().filter)
    }

    /// Sequence number of the latest entry addition, update, or removal on this timeline.
    async fn last_seq(&self) -> i64 {
        self.0.last_seq()
    }

    async fn entries(
        &self,
        cx: &Context<'_>,
        sort: EntrySortInput,
        after: Option<String>,
        #[graphql(default_with = "Some(DEFAULT_FIRST)")] first: Option<NonZeroUsize>,
        #[graphql(desc = "Include entries at or after this order_time.")] since: Option<Gql<Time>>,
        #[graphql(desc = "Include entries before this order_time.")] until: Option<Gql<Time>>,
    ) -> Result<Connection<OpaqueCursor<EntryCursor>, Gql<Entry>>> {
        let condition = TimelineEntriesCondition::builder()
            .timeline_id(self.0.id())
            .maybe_since(since.map(|time| time.0))
            .maybe_until(until.map(|time| time.0))
            .build();
        let query = TimelineEntriesQuery::builder()
            .sort(sort.into())
            .pagination(Pagination::new(
                after.as_deref().map(decode_cursor).transpose()?,
                first.unwrap_or(DEFAULT_FIRST).min(MAX_FIRST),
            ))
            .condition(condition)
            .build();
        let loader = cx.data::<DataLoader<RegistryLoader>>()?;
        let page = loader
            .load_one(query)
            .await?
            .ok_or_else(|| async_graphql::Error::new("Missing timeline entries page"))??;
        Ok(Gql(page).into())
    }

    async fn changes(
        &self,
        cx: &Context<'_>,
        since: i64,
        #[graphql(default = 100)] first: Option<i32>,
    ) -> Result<TimelineEntryChanges> {
        let limit = usize::try_from(first.unwrap_or(100).clamp(0, 500)).unwrap_or(0);
        let query = TimelineEntryChangesQuery::builder()
            .timeline_id(self.0.id())
            .since(since)
            .limit(limit)
            .build();
        let page = registry(cx)
            .list_timeline_entry_changes(query)
            .await
            .map_err(registry_error)?;

        Ok(TimelineEntryChanges {
            changes: page.changes.into_iter().map(Into::into).collect(),
            seq: page.seq,
            has_more: page.has_more,
        })
    }
}

impl From<Gql<query::Connection<Timeline>>>
    for Connection<OpaqueCursor<TimelineCursor>, Gql<Timeline>>
{
    fn from(Gql(page): Gql<query::Connection<Timeline>>) -> Self {
        let mut connection = Self::new(false, page.has_next_page);
        connection.edges.extend(page.nodes.into_iter().map(|node| {
            let cursor = OpaqueCursor(TimelineCursor::from(&node));
            Edge::new(cursor, Gql(node))
        }));
        connection
    }
}

impl From<Gql<query::Connection<Entry>>> for Connection<OpaqueCursor<EntryCursor>, Gql<Entry>> {
    fn from(Gql(page): Gql<query::Connection<Entry>>) -> Self {
        let mut connection = Self::new(false, page.has_next_page);
        connection.edges.extend(page.nodes.into_iter().map(|node| {
            let cursor = OpaqueCursor(EntryCursor::from(&node));
            Edge::new(cursor, Gql(node))
        }));
        connection
    }
}

/// Page of timeline entry changes for incremental sync, ordered by seq.
#[derive(SimpleObject)]
#[graphql(rename_fields = "snake_case")]
struct TimelineEntryChanges {
    changes: Vec<TimelineEntryChange>,
    /// Seq the client remembers after applying this page
    seq: i64,
    has_more: bool,
}

#[derive(Union)]
enum TimelineEntryChange {
    Upsert(TimelineEntryChangeUpsert),
    Remove(TimelineEntryChangeRemove),
}

#[derive(SimpleObject)]
#[graphql(rename_fields = "snake_case")]
struct TimelineEntryChangeUpsert {
    entry: Box<Gql<Entry>>,
}

#[derive(SimpleObject)]
#[graphql(rename_fields = "snake_case")]
struct TimelineEntryChangeRemove {
    entry_id: String,
}

impl From<query::TimelineEntryChange> for TimelineEntryChange {
    fn from(change: query::TimelineEntryChange) -> Self {
        match change {
            query::TimelineEntryChange::Upsert(node) => Self::Upsert(TimelineEntryChangeUpsert {
                entry: Box::new(Gql(*node)),
            }),
            query::TimelineEntryChange::Remove { entry_id } => {
                Self::Remove(TimelineEntryChangeRemove {
                    entry_id: entry_id.to_string(),
                })
            }
        }
    }
}
