use synd_domain::timeline::{CelText, TimelineName};

use super::{Filter, FilterCompileError, FilterCompiler, Timeline, TimelineId};
use crate::{SubscriberId, event::TimelineCreatedEvent};

/// Subscriber, name, and membership rule for a new timeline.
#[derive(Debug, Clone)]
pub struct CreateParams {
    pub subscriber_id: SubscriberId,
    pub name: TimelineName,
    pub filter_expression: CelText,
}

impl Timeline {
    pub(super) async fn create(
        params: CreateParams,
        compiler: &FilterCompiler,
    ) -> Result<(Self, TimelineCreatedEvent), FilterCompileError> {
        let expression = compiler.compile(&params.filter_expression).await?;
        let timeline = Self {
            id: TimelineId::generate(),
            subscriber_id: params.subscriber_id,
            name: params.name,
            filter: Filter::from(expression.as_ref()),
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
