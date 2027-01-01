use std::num::NonZeroUsize;

use async_graphql::{
    Context, ID, Object, Result, SimpleObject, Union,
    connection::{Connection, Edge, OpaqueCursor},
    dataloader::DataLoader,
};
use domain::feed::entry::Entry;
use domain::timeline::{Filter, Timeline, TimelineName};
use jiff::Timestamp;
use registry::query::{
    self, EntryCursor, Pagination, TimelineChangesQuery, TimelineCursor, TimelineEntries,
    TimelineEntriesCondition, TimelineEntriesQuery, Timelines,
};

use crate::gql::{
    RegistryLoader,
    adaptor::Gql,
    error::registry_error,
    query::{DEFAULT_FIRST, EntrySortInput, MAX_FIRST, decode_cursor},
    registry,
};

#[Object(name = "TimelineFilter")]
impl Gql<&Filter> {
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

    async fn filter(&self) -> Gql<&Filter> {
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
        #[graphql(desc = "Include entries at or after this order_time.")] since: Option<
            Gql<Timestamp>,
        >,
        #[graphql(desc = "Include entries before this order_time.")] until: Option<Gql<Timestamp>>,
    ) -> Result<Connection<OpaqueCursor<EntryCursor>, Gql<Entry>>> {
        let query = TimelineEntriesQuery {
            sort: sort.into(),
            pagination: Pagination {
                after: after.as_deref().map(decode_cursor).transpose()?,
                first: first.unwrap_or(DEFAULT_FIRST).min(MAX_FIRST),
            },
            condition: TimelineEntriesCondition {
                timeline_id: self.0.id(),
                since: since.map(|time| time.0),
                until: until.map(|time| time.0),
            },
        };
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
    ) -> Result<TimelineChanges> {
        let limit = usize::try_from(first.unwrap_or(100).clamp(0, 500)).unwrap_or(0);
        let page = registry(cx)
            .list_timeline_changes(TimelineChangesQuery {
                timeline_id: self.0.id(),
                since,
                limit,
            })
            .await
            .map_err(registry_error)?;

        Ok(TimelineChanges {
            changes: page.changes.into_iter().map(Into::into).collect(),
            seq: page.seq,
            has_more: page.has_more,
        })
    }
}

impl From<Gql<Timelines>> for Connection<OpaqueCursor<TimelineCursor>, Gql<Timeline>> {
    fn from(Gql(page): Gql<Timelines>) -> Self {
        let mut connection = Self::new(false, page.has_next_page);
        connection.edges.extend(page.nodes.into_iter().map(|node| {
            let cursor = OpaqueCursor(TimelineCursor::from(&node));
            Edge::new(cursor, Gql(node))
        }));
        connection
    }
}

impl From<Gql<TimelineEntries>> for Connection<OpaqueCursor<EntryCursor>, Gql<Entry>> {
    fn from(Gql(page): Gql<TimelineEntries>) -> Self {
        let mut connection = Self::new(false, page.has_next_page);
        connection.edges.extend(page.nodes.into_iter().map(|node| {
            let cursor = OpaqueCursor(EntryCursor::from(&node));
            Edge::new(cursor, Gql(node))
        }));
        connection
    }
}

/// Page of timeline changes for incremental sync, ordered by seq.
#[derive(SimpleObject)]
#[graphql(rename_fields = "snake_case")]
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
#[graphql(rename_fields = "snake_case")]
struct TimelineChangeUpsert {
    entry: Box<Gql<Entry>>,
}

#[derive(SimpleObject)]
#[graphql(rename_fields = "snake_case")]
struct TimelineChangeRemove {
    entry_id: String,
}

impl From<query::TimelineChange> for TimelineChange {
    fn from(change: query::TimelineChange) -> Self {
        match change {
            query::TimelineChange::Upsert(node) => Self::Upsert(TimelineChangeUpsert {
                entry: Box::new(Gql(*node)),
            }),
            query::TimelineChange::Remove { entry_id } => Self::Remove(TimelineChangeRemove {
                entry_id: entry_id.to_string(),
            }),
        }
    }
}
