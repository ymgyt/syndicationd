use toasty::{Embed, Model};
use uuid::Uuid;

use super::SubscriberId;
use crate::timeline::{self, Filter, FilterExpression};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
pub(crate) struct TimelineId(Uuid);

#[derive(Debug, Clone, PartialEq, Eq, Embed)]
pub(crate) struct TimelineName(String);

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

impl From<Timeline> for timeline::Timeline {
    fn from(timeline: Timeline) -> Self {
        Self {
            id: timeline.id.0.into(),
            name: timeline.name.0.into(),
            filter: Filter {
                expression: FilterExpression::new(timeline.filter_expression),
            },
        }
    }
}
