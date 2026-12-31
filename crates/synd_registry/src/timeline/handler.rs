use std::sync::Arc;

use synd_domain::{Timeline, timeline::Filter};
use synd_stdx::time::Clock;

use super::update::TimelineUpdate;
use crate::{
    CreateTimelineCommand, CreateTimelineOutput, FeedRegistryError, UpdateTimelineCommand,
    cel::CelCompiler,
    command::DeleteTimelineCommand,
    event::{RecordedEvents, TimelineCreatedEvent, TimelineDeletedEvent},
    handler::{CommandHandler, HandledCommand},
    sqlite::Db,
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
}

impl CommandHandler<CreateTimelineCommand> for TimelineHandler {
    type Output = CreateTimelineOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: CreateTimelineCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let program = self.compiler.compile(&command.filter_expression).await?;
        let filter = Filter::new_unchecked(program.source().into());
        let timeline = Timeline::new(command.name, filter);
        let event = TimelineCreatedEvent::from(&timeline);
        let recorded_events = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                tx.insert_timeline(&timeline).await?;
                Ok(tx.record_event(event, self.clock.now()).await?)
            })
            .await?;

        Ok(HandledCommand {
            output: CreateTimelineOutput {
                timeline_id: timeline.id,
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
                match timeline.update(command, &self.compiler).await? {
                    TimelineUpdate::Unchanged => Ok(RecordedEvents::empty()),
                    TimelineUpdate::Changed(event) => {
                        tx.save_timeline(&timeline).await?;
                        Ok(tx.record_event(event, self.clock.now()).await?)
                    }
                }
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
                Ok(tx.record_event(event, deleted_at).await?)
            })
            .await?;

        Ok(HandledCommand {
            output: (),
            recorded_events,
        })
    }
}
