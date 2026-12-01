use std::sync::Arc;

use synd_support::time::Clock;

use super::{Filter, FilterCompiler, SubscriberTimeline};
use crate::{
    CreateTimelineCommand, CreateTimelineOutput, FeedRegistryError, RegistryDbResult, TimelineId,
    UpdateTimelineCommand,
    db::model::{self, AsDb},
    event::{Event, EventJournalAppend, EventRecorder, RecordedEvents, TimelineCreatedEvent},
    handler::{CommandHandler, HandledCommand},
    sqlite::SqliteFeedRegistryDb,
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

    async fn record_event(
        &self,
        tx: &mut (impl EventJournalAppend + Send),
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

        let create_timeline = model::Timeline::create()
            .id(timeline_id.as_db())
            .subscriber_id(command.subscriber_id.as_db())
            .name(command.name.as_db())
            .filter_expression(expression.cel_text().as_str());
        let timeline_created = |command: CreateTimelineCommand| TimelineCreatedEvent {
            timeline_id,
            subscriber_id: command.subscriber_id,
            name: command.name,
            filter: Filter::from(expression.as_ref()),
        };

        let mut db = self.db.toasty.clone();
        let mut tx = db.transaction().await?;
        create_timeline
            .exec(&mut tx)
            .await
            .map_err(|err| FeedRegistryError::from_timeline_write(err, &command.name))?;

        let event = timeline_created(command);
        let recorded_events = self.record_event(&mut tx, event).await?;
        tx.commit().await?;

        Ok(HandledCommand {
            output: CreateTimelineOutput { timeline_id },
            recorded_events,
        })
    }
}

impl CommandHandler<UpdateTimelineCommand> for TimelineHandler<SqliteFeedRegistryDb> {
    type Output = ();
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: UpdateTimelineCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let mut db = self.db.toasty.clone();
        let mut tx = db.transaction().await?;
        let SubscriberTimeline {
            subscriber_id,
            mut timeline,
        } = model::Timeline::load(&mut tx, command.timeline_id).await?;
        let update = timeline.update(command).await?;
        let recorded_events = if update.has_changes() {
            let event = update.into_event(timeline.id, subscriber_id);
            timeline.save(&mut tx).await?;
            self.record_event(&mut tx, event).await?
        } else {
            RecordedEvents::empty()
        };
        tx.commit().await?;

        Ok(HandledCommand {
            output: (),
            recorded_events,
        })
    }
}
