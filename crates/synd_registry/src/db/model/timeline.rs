use toasty::{Embed, Executor, Model, schema::QueryMany, stmt::Query};
use uuid::Uuid;

use super::{AsDb, SubscriberId};
use crate::{
    FeedRegistryError,
    timeline::{self, Filter, SubscriberTimeline},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
pub(crate) struct TimelineId(Uuid);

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
#[unique(subscriber_id, name)]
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
}

impl Timeline {
    pub(crate) async fn load(
        executor: &mut impl Executor,
        timeline_id: timeline::TimelineId,
    ) -> Result<SubscriberTimeline, FeedRegistryError> {
        Self::filter_by_id(timeline_id.as_db())
            .first()
            .exec(executor)
            .await?
            .map(SubscriberTimeline::from)
            .ok_or(FeedRegistryError::TimelineNotFound { timeline_id })
    }

    pub(crate) fn by_id_for_subscriber(
        id: TimelineId,
        subscriber_id: SubscriberId,
    ) -> QueryMany<Self> {
        Self::filter_by_id(id).filter(Self::fields().subscriber_id().eq(subscriber_id))
    }

    pub(crate) fn last_seq_for(id: TimelineId, subscriber_id: SubscriberId) -> Query<Option<i64>> {
        Self::by_id_for_subscriber(id, subscriber_id)
            .select(Self::fields().last_seq())
            .first()
    }
}

impl timeline::Timeline {
    pub(crate) async fn save(&self, executor: &mut impl Executor) -> Result<(), FeedRegistryError> {
        Timeline::update_by_id(self.id.as_db())
            .name(self.name.as_db())
            .filter_expression(self.filter.expression.as_str())
            .exec(executor)
            .await
            .map_err(|err| FeedRegistryError::from_timeline_write(err, &self.name))
    }
}

impl From<Timeline> for SubscriberTimeline {
    fn from(row: Timeline) -> Self {
        Self {
            subscriber_id: row.subscriber_id.into(),
            timeline: timeline::Timeline {
                id: row.id.0.into(),
                name: row.name.0.into(),
                last_seq: row.last_seq,
                filter: Filter {
                    expression: row.filter_expression.into(),
                },
            },
        }
    }
}

impl From<Timeline> for timeline::Timeline {
    fn from(row: Timeline) -> Self {
        SubscriberTimeline::from(row).timeline
    }
}
