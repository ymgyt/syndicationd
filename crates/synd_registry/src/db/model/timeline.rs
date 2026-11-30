use toasty::{Embed, Model, schema::QueryMany, stmt::Query};
use uuid::Uuid;

use super::{AsDb, SubscriberId};
use crate::timeline::{self, Filter};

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

impl From<Timeline> for timeline::Timeline {
    fn from(timeline: Timeline) -> Self {
        Self {
            id: timeline.id.0.into(),
            name: timeline.name.0.into(),
            last_seq: timeline.last_seq,
            filter: Filter {
                expression: timeline.filter_expression.into(),
            },
        }
    }
}
