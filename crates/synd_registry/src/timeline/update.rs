use super::{Filter, FilterCompileError, FilterCompiler, Timeline};
use crate::{UpdateTimelineCommand, event::TimelineUpdatedEvent};

/// Outcome of applying an update to a timeline.
pub(super) enum TimelineUpdate {
    Unchanged,
    Changed(TimelineUpdatedEvent),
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
        if name.is_none() && cel_text.is_none() {
            return Ok(TimelineUpdate::Unchanged);
        }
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
        Ok(TimelineUpdate::Changed(TimelineUpdatedEvent {
            timeline_id: self.id,
            subscriber_id: self.subscriber_id.clone(),
            name,
            filter,
        }))
    }
}
