use jiff::Timestamp;
use synd_domain::{
    feed::entry,
    timeline::{Filter, TimelineAttrs},
};
use toasty::{
    Deferred, Embed, Executor, Model,
    schema::QueryMany,
    stmt::{Expr, Query, in_list},
};
use uuid::Uuid;

use super::{AsDb, Entry};
use crate::{
    RegistryDbError, RegistryDbResult,
    query::{
        EntrySortKey, SortDirection, TimelineChange, TimelineChangesQuery, TimelineEntriesQuery,
        TimelineSortKey, TimelinesQuery,
    },
    sqlite::pagination::{PageSizeExt, after_entry},
    timeline,
};

// Toasty cannot serialize range comparisons on embedded UUIDs in SQLite.
type TimelineId = Uuid;

impl AsDb for timeline::TimelineId {
    type Db = TimelineId;

    fn as_db(&self) -> TimelineId {
        self.as_uuid()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Embed)]
pub(crate) struct TimelineName(String);

impl AsDb for synd_domain::timeline::TimelineName {
    type Db = TimelineName;

    fn as_db(&self) -> TimelineName {
        TimelineName(self.as_str().to_owned())
    }
}

/// A named timeline and its membership rule.
#[derive(Debug, Model)]
#[table = "timeline"]
pub(crate) struct Timeline {
    #[key]
    #[column("timeline_id")]
    id: TimelineId,
    name: TimelineName,
    #[default(0)]
    last_seq: i64,
    #[default("true".to_owned())]
    filter_expression: String,
    deleted_at: Option<Timestamp>,
}

impl Timeline {
    pub(crate) fn active() -> QueryMany<Self> {
        Self::filter(Self::fields().deleted_at().is_none())
    }

    pub(crate) fn page(query: &TimelinesQuery) -> QueryMany<Self> {
        let TimelineSortKey::Name = query.sort.key;
        let fields = Self::fields();
        let mut rows = Self::active();
        if let Some(cursor) = &query.pagination.after {
            let name = cursor.name.as_db();
            let id = cursor.timeline_id.as_db();
            // Keep the name range explicit so SQLite can seek into the index.
            let different_name = fields.name().ne(name.clone());
            rows = rows.filter(match query.sort.direction {
                SortDirection::Asc => fields
                    .name()
                    .ge(name)
                    .and(different_name.or(fields.id().gt(id))),
                SortDirection::Desc => fields
                    .name()
                    .le(name)
                    .and(different_name.or(fields.id().lt(id))),
            });
        }
        match query.sort.direction {
            SortDirection::Asc => rows
                .order_by(fields.name().asc())
                .order_by(fields.id().asc()),
            SortDirection::Desc => rows
                .order_by(fields.name().desc())
                .order_by(fields.id().desc()),
        }
        .limit(query.pagination.first.get().with_lookahead())
    }

    pub(crate) fn by_id(id: TimelineId) -> QueryMany<Self> {
        Self::active().filter(Self::fields().id().eq(id))
    }

    pub(crate) fn for_ids(ids: &[timeline::TimelineId]) -> QueryMany<Self> {
        let ids = ids.iter().map(AsDb::as_db).collect::<Vec<_>>();
        Self::active().filter(in_list(Self::fields().id(), ids))
    }

    pub(crate) async fn find(
        executor: &mut impl Executor,
        timeline_id: timeline::TimelineId,
    ) -> RegistryDbResult<Option<timeline::Timeline>> {
        Ok(Self::by_id(timeline_id.as_db())
            .first()
            .exec(executor)
            .await?
            .map(timeline::Timeline::from))
    }

    pub(crate) fn last_seq_for(id: TimelineId) -> Query<Option<i64>> {
        Self::by_id(id).select(Self::fields().last_seq()).first()
    }
}

impl From<Timeline> for timeline::Timeline {
    fn from(row: Timeline) -> Self {
        Self::restore(
            row.id.into(),
            TimelineAttrs {
                name: row.name.0.into(),
                filter: Filter::new_unchecked(row.filter_expression.into()),
            },
            row.last_seq,
        )
    }
}

/// The latest membership change for an entry, retained after removal for sync.
#[derive(Debug, Model)]
#[table = "timeline_entry"]
#[key(partition = timeline_id, local = entry_id)]
pub(crate) struct TimelineEntry {
    timeline_id: TimelineId,
    #[belongs_to(key = timeline_id, references = id)]
    timeline: Deferred<Timeline>,
    entry_id: String,
    #[belongs_to(key = entry_id, references = id)]
    entry: Deferred<Entry>,
    order_time: Timestamp,
    pub(crate) seq: i64,
    deleted: bool,
}

impl TimelineEntry {
    pub(crate) fn for_timeline(query: &TimelineEntriesQuery) -> QueryMany<Self> {
        let condition = query.condition;
        let active = Timeline::by_id(condition.timeline_id.as_db()).select(Timeline::fields().id());
        let fields = Self::fields();
        let mut rows = Self::filter(fields.timeline_id().in_query(active))
            .filter(fields.deleted().eq(false))
            .filter(Self::in_time_range(condition.since, condition.until));
        let EntrySortKey::OrderTime = query.sort.key;
        if let Some(cursor) = &query.pagination.after {
            rows = rows.filter(after_entry(
                fields.order_time(),
                fields.entry_id(),
                cursor,
                query.sort.direction,
            ));
        }
        match query.sort.direction {
            SortDirection::Asc => rows
                .order_by(fields.order_time().asc())
                .order_by(fields.entry_id().asc()),
            SortDirection::Desc => rows
                .order_by(fields.order_time().desc())
                .order_by(fields.entry_id().desc()),
        }
        .limit(query.pagination.first.get().with_lookahead())
        .include(fields.entry())
    }

    pub(crate) fn changes_since(query: &TimelineChangesQuery) -> QueryMany<Self> {
        let fields = Self::fields();
        Self::filter(fields.timeline_id().eq(query.timeline_id.as_db()))
            .filter(fields.seq().gt(query.since))
            .order_by(fields.seq().asc())
            .limit(query.limit.with_lookahead())
            .include(fields.entry())
    }

    fn in_time_range(since: Option<Timestamp>, until: Option<Timestamp>) -> Expr<bool> {
        let lower = since.map(|time| Self::fields().order_time().ge(time));
        let upper = until.map(|time| Self::fields().order_time().lt(time));
        Expr::and_all(lower.into_iter().chain(upper))
    }
}

impl TryFrom<TimelineEntry> for entry::Entry {
    type Error = RegistryDbError;

    fn try_from(row: TimelineEntry) -> Result<Self, Self::Error> {
        if row.entry.is_unloaded() {
            return Err(RegistryDbError::invariant(
                "timeline entry loaded without its article",
            ));
        }
        row.entry.into_inner().try_into()
    }
}

impl TryFrom<TimelineEntry> for TimelineChange {
    type Error = RegistryDbError;

    fn try_from(row: TimelineEntry) -> Result<Self, Self::Error> {
        if row.deleted {
            return Ok(Self::Remove {
                entry_id: row.entry_id.parse().map_err(RegistryDbError::permanent)?,
            });
        }
        Ok(Self::Upsert(Box::new(row.try_into()?)))
    }
}
