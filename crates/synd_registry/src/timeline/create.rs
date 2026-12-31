use synd_domain::timeline::{CelSrc, Filter, TimelineName};

use super::{Timeline, TimelineId};
use crate::{
    cel::{FilterCompileError, FilterCompiler},
    event::TimelineCreatedEvent,
};

/// Name and membership rule for a new timeline.
#[derive(Debug, Clone)]
pub struct CreateParams {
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
            name: params.name,
            filter,
            last_seq: 0,
            deleted_at: None,
        };
        let event = TimelineCreatedEvent {
            timeline_id: timeline.id,
            name: timeline.name.clone(),
            filter: timeline.filter.clone(),
        };
        Ok((timeline, event))
    }
}
