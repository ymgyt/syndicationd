use async_graphql::{
    Context, ID, Object, Result, SimpleObject, Union,
    connection::{Connection, Edge},
};
use synd_feed::types::{Time, TimelineName};
use synd_registry::{
    query::{
        self, TimelineChangesQuery, TimelineEntriesPage, TimelineEntriesQuery, TimelineEntryCursor,
    },
    timeline::{self, CelText},
};

use super::Entry;
use crate::gql::{adaptor::Gql, registry};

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
