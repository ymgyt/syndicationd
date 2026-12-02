use chrono::{DateTime, Utc};
use synd_support::time::Clock;

use crate::{
    error::RegistryDbResult,
    event::{Event, EventJournalAppend, RecordedEvents},
};

/// Records journal events and the wake summary as one operation.
pub struct EventRecorder<'a, Tx, C: ?Sized> {
    tx: &'a mut Tx,
    recorded: &'a mut RecordedEvents,
    clock: &'a C,
}

impl<'a, Tx, C: ?Sized> EventRecorder<'a, Tx, C> {
    pub fn new(tx: &'a mut Tx, recorded: &'a mut RecordedEvents, clock: &'a C) -> Self {
        Self {
            tx,
            recorded,
            clock,
        }
    }
}

impl<Tx, C> EventRecorder<'_, Tx, C>
where
    Tx: EventJournalAppend + Send,
    C: Clock + ?Sized,
{
    pub async fn record<E>(&mut self, event: E) -> RegistryDbResult<()>
    where
        E: Into<Event>,
    {
        self.record_at(event, self.clock.now()).await
    }

    pub(crate) async fn record_at(
        &mut self,
        event: impl Into<Event>,
        occurred_at: DateTime<Utc>,
    ) -> RegistryDbResult<()> {
        #[expect(
            clippy::disallowed_methods,
            reason = "EventRecorder is the recording boundary for journal appends"
        )]
        let event_type = self.tx.append_event(event.into(), occurred_at).await?;
        self.recorded.push(event_type);
        Ok(())
    }

    pub async fn record_all<I, E>(&mut self, events: I) -> RegistryDbResult<()>
    where
        I: IntoIterator<Item = E>,
        E: Into<Event>,
    {
        for event in events {
            self.record(event).await?;
        }
        Ok(())
    }
}
