use std::sync::Arc;

use domain::{
    Timeline,
    entity::{FieldPatch, Update},
    timeline::{CelSrc, TimelineAttrs, TimelineFilter, TimelinePatch},
};
use stdx::time::Clock;

use crate::{
    CreateTimelineCommand, CreateTimelineOutput, FeedRegistryError, UpdateTimelineCommand,
    cel::{CelCompiler, FilterCompileError},
    command::DeleteTimelineCommand,
    db::Db,
    handler::{CommandHandler, HandledCommand},
    journal::{
        InternalEvent, RecordedEvents, TimelineCreatedEvent, TimelineDeletedEvent,
        TimelineUpdatedEvent,
    },
};

#[derive(Clone)]
pub(crate) struct TimelineHandler {
    db: Db,
    compiler: CelCompiler,
    clock: Arc<dyn Clock>,
}

impl TimelineHandler {
    pub(crate) fn new(db: Db, clock: Arc<dyn Clock>, compiler: CelCompiler) -> Self {
        Self {
            db,
            compiler,
            clock,
        }
    }

    async fn compile_filter(&self, src: &CelSrc) -> Result<TimelineFilter, FilterCompileError> {
        let program = self.compiler.compile(src).await?;
        Ok(TimelineFilter::new_unchecked(program.source().into()))
    }
}

impl CommandHandler<CreateTimelineCommand> for TimelineHandler {
    type Output = CreateTimelineOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: CreateTimelineCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let filter = self.compile_filter(&command.filter_expression).await?;
        let timeline = Timeline::new(TimelineAttrs {
            name: command.name,
            filter,
        });
        let event = TimelineCreatedEvent::from(&timeline);
        let recorded_events = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                tx.insert_timeline(&timeline).await?;
                Ok(tx
                    .record_event(InternalEvent::new(self.clock.now(), event))
                    .await?)
            })
            .await?;

        Ok(HandledCommand {
            output: CreateTimelineOutput {
                timeline_id: timeline.id(),
            },
            recorded_events,
        })
    }
}

impl CommandHandler<UpdateTimelineCommand> for TimelineHandler {
    type Output = ();
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: UpdateTimelineCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let recorded_events = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                let timeline_id = command.timeline_id;
                let mut timeline = tx
                    .find_timeline(timeline_id)
                    .await?
                    .ok_or(FeedRegistryError::TimelineNotFound { timeline_id })?;
                let patch = TimelinePatch {
                    name: command.name.map_or(FieldPatch::Keep, FieldPatch::Set),
                    filter: match &command.filter_expression {
                        Some(src) => FieldPatch::Set(self.compile_filter(src).await?),
                        None => FieldPatch::Keep,
                    },
                };
                let Update::Changed(change) = timeline.update(patch) else {
                    return Ok(RecordedEvents::empty());
                };
                tx.save_timeline(&timeline).await?;
                let event = TimelineUpdatedEvent {
                    timeline_id,
                    filter_changed: change.filter_changed,
                };
                Ok(tx
                    .record_event(InternalEvent::new(self.clock.now(), event))
                    .await?)
            })
            .await?;

        Ok(HandledCommand {
            output: (),
            recorded_events,
        })
    }
}

impl CommandHandler<DeleteTimelineCommand> for TimelineHandler {
    type Output = ();
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: DeleteTimelineCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let recorded_events = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                let timeline_id = command.timeline_id;
                let deleted_at = self.clock.now();
                tx.soft_delete_timeline(timeline_id, deleted_at).await?;
                let event = TimelineDeletedEvent { timeline_id };
                Ok(tx
                    .record_event(InternalEvent::new(deleted_at, event))
                    .await?)
            })
            .await?;

        Ok(HandledCommand {
            output: (),
            recorded_events,
        })
    }
}
