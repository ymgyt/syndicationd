use synd_domain::timeline::{CelSrc, Filter, TimelineName};

use super::{Timeline, TimelineId};
use crate::{
    SubscriberId,
    cel::{FilterCompileError, FilterCompiler},
    event::TimelineCreatedEvent,
};

/// Subscriber, name, and membership rule for a new timeline.
#[derive(Debug, Clone)]
pub struct CreateParams {
    pub subscriber_id: SubscriberId,
    pub name: TimelineName,
    pub filter_expression: CelSrc,
}

impl Timeline {
    pub(super) async fn create(
        params: CreateParams,
        compiler: &FilterCompiler,
    ) -> Result<(Self, TimelineCreatedEvent), FilterCompileError> {
        let filter = Filter::compile(params.filter_expression, compiler).await?;
        let timeline = Self {
            id: TimelineId::generate(),
            subscriber_id: params.subscriber_id,
            name: params.name,
            filter,
            last_seq: 0,
            deleted_at: None,
        };
        let event = TimelineCreatedEvent {
            timeline_id: timeline.id,
            subscriber_id: timeline.subscriber_id.clone(),
            name: timeline.name.clone(),
            filter: timeline.filter.clone(),
        };
        Ok((timeline, event))
    }
}
