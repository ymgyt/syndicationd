use super::{Filter, FilterCompileError, FilterCompiler, Timeline};
use crate::{UpdateTimelineCommand, event::TimelineUpdatedEvent};

impl Timeline {
    pub(super) async fn update(
        &mut self,
        command: &UpdateTimelineCommand,
        compiler: &FilterCompiler,
    ) -> Result<Option<TimelineUpdatedEvent>, FilterCompileError> {
        let name = command.name.as_ref().filter(|&name| name != &self.name);
        let cel_text = command
            .filter_expression
            .as_ref()
            .filter(|&expr| expr != &self.filter.expression);
        let filter = match cel_text {
            Some(text) => {
                let expression = compiler.compile(text).await?;
                Some(Filter::from(expression.as_ref()))
            }
            None => None,
        };

        if name.is_none() && filter.is_none() {
            return Ok(None);
        }
        if let Some(name) = name {
            self.name.clone_from(name);
        }
        if let Some(filter) = &filter {
            self.filter.clone_from(filter);
        }
        Ok(Some(TimelineUpdatedEvent {
            timeline_id: self.id,
            subscriber_id: command.subscriber_id.clone(),
            name: name.cloned(),
            filter,
        }))
    }
}
