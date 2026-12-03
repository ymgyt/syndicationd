use std::sync::Arc;

use chrono::{DateTime, Utc};
use synd_support::time::Clock;

use super::{FilterCompiler, Timeline, update::TimelineUpdate};
use crate::{
    CreateTimelineCommand, CreateTimelineOutput, FeedRegistryError, UpdateTimelineCommand,
    command::DeleteTimelineCommand,
    event::{Event, EventRecorder, RecordedEvents},
    handler::{CommandHandler, HandledCommand},
    sqlite::db2,
};

#[derive(Clone)]
pub(crate) struct TimelineHandler {
    db: db2::Db,
    compiler: FilterCompiler,
    clock: Arc<dyn Clock>,
}

impl TimelineHandler {
    pub(crate) fn new(db: db2::Db, clock: Arc<dyn Clock>, compiler: FilterCompiler) -> Self {
        Self {
            db,
            compiler,
            clock,
        }
    }

    async fn record_event(
        &self,
        tx: &mut db2::Transaction<'_>,
        event: impl Into<Event>,
        occurred_at: DateTime<Utc>,
    ) -> Result<RecordedEvents, FeedRegistryError> {
        let mut recorded = RecordedEvents::with_capacity(1);
        EventRecorder::new(tx, &mut recorded, self.clock.as_ref())
            .record_at(event, occurred_at)
            .await?;
        Ok(recorded)
    }
}

impl CommandHandler<CreateTimelineCommand> for TimelineHandler {
    type Output = CreateTimelineOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: CreateTimelineCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let (timeline, event) = Timeline::create(command, &self.compiler).await?;
        let recorded_events = self
            .db
            .with_write_tx(async |tx| {
                tx.insert_timeline(&timeline).await?;
                self.record_event(tx, event, self.clock.now()).await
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
            .with_write_tx(async |tx| {
                let timeline_id = command.timeline_id;
                let mut timeline = tx
                    .find_timeline(timeline_id)
                    .await?
                    .ok_or(FeedRegistryError::TimelineNotFound { timeline_id })?;
                match timeline.update(command).await? {
                    TimelineUpdate::Unchanged => Ok(RecordedEvents::empty()),
                    TimelineUpdate::Changed(event) => {
                        tx.save_timeline(&timeline).await?;
                        self.record_event(tx, event, self.clock.now()).await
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
            .with_write_tx(async |tx| {
                let timeline_id = command.timeline_id;
                let mut timeline = tx
                    .find_timeline(timeline_id)
                    .await?
                    .ok_or(FeedRegistryError::TimelineNotFound { timeline_id })?;
                let deleted_at = self.clock.now();
                let event = timeline.soft_delete(deleted_at);
                tx.save_timeline(&timeline).await?;
                self.record_event(tx, event, deleted_at).await
            })
            .await?;

        Ok(HandledCommand {
            output: (),
            recorded_events,
        })
    }
}
