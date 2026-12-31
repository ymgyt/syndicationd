use synd_domain::timeline::Filter;

use super::Timeline;
use crate::{
    UpdateTimelineCommand,
    cel::{CelCompiler, FilterCompileError},
    event::TimelineUpdatedEvent,
};

/// Outcome of applying an update to a timeline.
pub(super) enum TimelineUpdate {
    Unchanged,
    Changed(TimelineUpdatedEvent),
}

impl Timeline {
    pub(super) async fn update(
        &mut self,
        command: UpdateTimelineCommand,
        compiler: &CelCompiler,
    ) -> Result<TimelineUpdate, FilterCompileError> {
        let name = command.name.filter(|name| name != &self.name);
        let src = command
            .filter_expression
            .filter(|expr| expr != self.filter.expression());
        if name.is_none() && src.is_none() {
            return Ok(TimelineUpdate::Unchanged);
        }
        let filter = match src {
            Some(src) => {
                compiler.compile(&src).await?;
                Some(Filter::new_unchecked(src))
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
            name,
            filter,
        }))
    }
}
