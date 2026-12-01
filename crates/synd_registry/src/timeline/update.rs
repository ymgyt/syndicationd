use synd_feed::types::TimelineName;

use super::{Filter, FilterCompileError, FilterCompiler, Timeline};
use crate::{SubscriberId, TimelineId, UpdateTimelineCommand, event::TimelineUpdatedEvent};

/// New values of the fields changed by one timeline update.
pub(super) struct TimelineUpdate {
    name: Option<TimelineName>,
    filter: Option<Filter>,
}

impl TimelineUpdate {
    pub(super) fn has_changes(&self) -> bool {
        self.name.is_some() || self.filter.is_some()
    }

    pub(super) fn into_event(
        self,
        timeline_id: TimelineId,
        subscriber_id: SubscriberId,
    ) -> TimelineUpdatedEvent {
        TimelineUpdatedEvent {
            timeline_id,
            subscriber_id,
            name: self.name,
            filter: self.filter,
        }
    }
}

impl Timeline {
    pub(super) async fn update(
        &mut self,
        command: UpdateTimelineCommand,
    ) -> Result<TimelineUpdate, FilterCompileError> {
        let name = command.name.filter(|name| name != &self.name);
        let cel_text = command
            .filter_expression
            .as_ref()
            .filter(|&expr| expr != &self.filter.expression);
        let filter = match cel_text {
            Some(text) => {
                let expression = FilterCompiler::shared().compile(text).await?;
                Some(Filter::from(expression.as_ref()))
            }
            None => None,
        };

        if let Some(name) = &name {
            self.name.clone_from(name);
        }
        if let Some(filter) = &filter {
            self.filter.clone_from(filter);
        }
        Ok(TimelineUpdate { name, filter })
    }
}
