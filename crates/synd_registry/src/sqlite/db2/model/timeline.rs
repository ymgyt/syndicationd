use toasty::{
    Deferred, Embed, Executor, Model,
    schema::QueryMany,
    stmt::{Query, Timestamp},
};
use uuid::Uuid;

use super::{AsDb, Entry, SubscriberId, utc_datetime};
use crate::{
    RegistryDbResult,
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
            deleted_at: row.deleted_at.map(utc_datetime),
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
    order_time: String,
    seq: i64,
    deleted: bool,
}
