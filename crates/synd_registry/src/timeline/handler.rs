use std::sync::Arc;

use synd_support::time::Clock;

use super::{Filter, FilterCompiler};
use crate::{
    CreateTimelineCommand, CreateTimelineOutput, FeedRegistryError, RegistryDbResult, TimelineId,
    UpdateTimelineCommand,
    db::{
        FeedRegistryDb, FeedRegistryDbExt, TimelineDb,
        model::{self, AsDb},
    },
    event::{Event, EventRecorder, RecordedEvents, TimelineCreatedEvent},
    handler::{CommandHandler, HandledCommand},
    sqlite::{SqliteFeedRegistryDb, ToastyErrorExt},
};

#[derive(Clone)]
pub(crate) struct TimelineHandler<S> {
    db: S,
    compiler: FilterCompiler,
    clock: Arc<dyn Clock>,
}

impl<S> TimelineHandler<S> {
    pub(crate) fn new(db: S, clock: Arc<dyn Clock>, compiler: FilterCompiler) -> Self {
        Self {
            db,
            compiler,
            clock,
        }
    }
}

impl<S: FeedRegistryDb> TimelineHandler<S> {
    async fn record_event(
        &self,
        tx: &mut S::Tx<'_>,
        event: impl Into<Event>,
    ) -> RegistryDbResult<RecordedEvents> {
        let mut recorded = RecordedEvents::with_capacity(1);
        EventRecorder::new(tx, &mut recorded, self.clock.as_ref())
            .record(event)
            .await?;
        Ok(recorded)
    }
}

impl CommandHandler<CreateTimelineCommand> for TimelineHandler<SqliteFeedRegistryDb> {
    type Output = CreateTimelineOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: CreateTimelineCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let expression = self.compiler.compile(&command.filter_expression).await?;
        let timeline_id = TimelineId::generate();
        let mut db = self.db.toasty.clone();
        let mut tx = db.transaction().await?;

        match model::Timeline::create()
            .id(timeline_id.as_db())
            .subscriber_id(command.subscriber_id.as_db())
            .name(command.name.as_db())
            .filter_expression(expression.cel_text().as_str())
            .exec(&mut tx)
            .await
        {
            Ok(_) => {}
            // (subscriber_id, name) is the timeline table's only UNIQUE constraint.
            Err(err) if err.is_unique_violation() => {
                return Err(FeedRegistryError::TimelineNameAlreadyExists { name: command.name });
            }
            Err(err) => return Err(err.into()),
        }

        let event = TimelineCreatedEvent {
            timeline_id,
            subscriber_id: command.subscriber_id,
            name: command.name,
            filter: Filter::from(expression.as_ref()),
        };
        let mut recorded_events = RecordedEvents::with_capacity(1);
        EventRecorder::new(&mut tx, &mut recorded_events, self.clock.as_ref())
            .record(event)
            .await?;
        tx.commit().await?;

        Ok(HandledCommand {
            output: CreateTimelineOutput { timeline_id },
            recorded_events,
        })
    }
}

impl<S> CommandHandler<UpdateTimelineCommand> for TimelineHandler<S>
where
    S: FeedRegistryDb,
    for<'tx> S::Tx<'tx>: TimelineDb,
{
    type Output = ();
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: UpdateTimelineCommand,
    ) -> Result<HandledCommand<()>, FeedRegistryError> {
        self.db
            .with_tx(async |tx| self.update_with(tx, command).await)
            .await
    }
}

impl<S> TimelineHandler<S>
where
    S: FeedRegistryDb,
    for<'tx> S::Tx<'tx>: TimelineDb,
{
    async fn update_with(
        &self,
        tx: &mut S::Tx<'_>,
        command: UpdateTimelineCommand,
    ) -> Result<HandledCommand<()>, FeedRegistryError> {
        let timeline_id = command.timeline_id;
        let mut timeline = tx
            .load_timeline(&command.subscriber_id, timeline_id)
            .await?
            .ok_or(FeedRegistryError::TimelineNotFound { timeline_id })?;
        let recorded_events = if let Some(event) = timeline.update(&command, &self.compiler).await?
        {
            tx.save_timeline(&command.subscriber_id, &timeline).await?;
            self.record_event(tx, event).await?
        } else {
            RecordedEvents::empty()
        };
        Ok(HandledCommand {
            output: (),
            recorded_events,
        })
    }
}
