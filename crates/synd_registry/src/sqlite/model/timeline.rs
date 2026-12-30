use jiff::Timestamp;
use synd_feed::entry::EntryId;
use toasty::{
    Deferred, Embed, Executor, Model,
    schema::QueryMany,
    stmt::{Expr, IntoExpr, Query},
};
use uuid::Uuid;

use super::{AsDb, Entry, SubscriberId};
use crate::{
    RegistryDbError, RegistryDbResult,
    query::{TimelineChange, TimelineChangesQuery, TimelineEntriesQuery, TimelineEntryCursor},
    sqlite::pagination::PageSizeExt,
    timeline::{self, Filter},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
pub(crate) struct TimelineId(Uuid);

impl From<TimelineId> for timeline::TimelineId {
    fn from(id: TimelineId) -> Self {
        id.0.into()
    }
}

impl AsDb for timeline::TimelineId {
    type Db = TimelineId;

    fn as_db(&self) -> TimelineId {
        TimelineId(self.as_uuid())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Embed)]
pub(crate) struct TimelineName(String);

impl AsDb for synd_feed::types::TimelineName {
    type Db = TimelineName;

    fn as_db(&self) -> TimelineName {
        TimelineName(self.as_str().to_owned())
    }
}

/// A subscriber's named timeline and its membership rule.
#[derive(Debug, Model)]
#[table = "timeline"]
pub(crate) struct Timeline {
    #[key]
    #[column("timeline_id")]
    id: TimelineId,
    subscriber_id: SubscriberId,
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

    pub(crate) async fn list(
        executor: &mut impl Executor,
        subscriber_id: SubscriberId,
    ) -> RegistryDbResult<Vec<timeline::Timeline>> {
        Ok(Self::active()
            .filter(Self::fields().subscriber_id().eq(subscriber_id))
            .order_by(Self::fields().name().asc())
            .exec(executor)
            .await?
            .into_iter()
            .map(timeline::Timeline::from)
            .collect())
    }

    fn by_id(id: TimelineId) -> QueryMany<Self> {
        Self::active().filter(Self::fields().id().eq(id))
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
        Self {
            id: row.id.into(),
            subscriber_id: row.subscriber_id.into(),
            name: row.name.0.into(),
            last_seq: row.last_seq,
            deleted_at: row.deleted_at,
            filter: Filter {
                expression: row.filter_expression.into(),
            },
        }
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
        let active = Timeline::by_id(query.timeline_id.as_db()).select(Timeline::fields().id());
        let fields = Self::fields();
        Self::filter(fields.timeline_id().in_query(active))
            .filter(fields.deleted().eq(false))
            .filter(Self::in_time_range(query.since, query.until))
            .filter(Self::after_cursor(query.after.as_ref()))
            .order_by(fields.order_time().desc())
            .order_by(fields.entry_id().desc())
            .limit(query.first.with_lookahead())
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

    fn after_cursor(after: Option<&TimelineEntryCursor>) -> Expr<bool> {
        match after {
            Some(cursor) => {
                let fields = Self::fields();
                let time = cursor.order_time();
                // Keep an index bound while avoiding Toasty's tuple comparison with a timestamp.
                fields.order_time().le(time).and(
                    fields.order_time().lt(time).or(fields
                        .order_time()
                        .eq(time)
                        .and(fields.entry_id().lt(cursor.entry_id().as_str()))),
                )
            }
            None => true.into_expr(),
        }
    }
}

impl TryFrom<TimelineEntry> for timeline::TimelineEntry {
    type Error = RegistryDbError;

    fn try_from(row: TimelineEntry) -> Result<Self, Self::Error> {
        if row.entry.is_unloaded() {
            return Err(RegistryDbError::invariant(
                "timeline entry loaded without its article",
            ));
        }
        let entry = row.entry.into_inner();
        Ok(Self {
            feed_id: entry.feed_id.into(),
            entry: entry.try_into()?,
        })
    }
}

impl TryFrom<TimelineEntry> for TimelineChange {
    type Error = RegistryDbError;

    fn try_from(row: TimelineEntry) -> Result<Self, Self::Error> {
        if row.deleted {
            return Ok(Self::Remove {
                entry_id: EntryId::parse(row.entry_id).map_err(RegistryDbError::permanent)?,
            });
        }
        Ok(Self::Upsert(Box::new(row.try_into()?)))
    }
}
