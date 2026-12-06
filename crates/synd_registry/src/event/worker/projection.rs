use std::{future::Future, sync::Arc};

use synd_support::time::Clock;
use tracing::debug;

use super::{EventWorker, ReadInputBatch, Trigger, WorkerId, WorkerResult};
use crate::{
    event::{
        Event, EventInterests, EventJournal, InputBatch, Processor, ProcessorResult, Reaction,
        RecordedEvents,
    },
    sqlite::db2,
};

/// Projects journal inputs in the worker's Toasty transaction.
pub(crate) trait Projector2: Processor {
    fn project(
        &mut self,
        tx: &mut db2::Transaction<'_>,
        input: Self::Input,
    ) -> impl Future<Output = ProcessorResult<Vec<Event>>> + Send;

    fn project_batch(
        &mut self,
        tx: &mut db2::Transaction<'_>,
        batch: InputBatch<Self::Input>,
    ) -> impl Future<Output = ProcessorResult<Vec<Event>>> + Send {
        async move {
            let mut events = Vec::new();
            for input in batch.into_inputs() {
                match self.project(tx, input).await {
                    Ok(produced) => events.extend(produced),
                    Err(err) => err.skip_permanent(self.id(), "input")?,
                }
            }
            Ok(events)
        }
    }
}

/// Commits a projection's state, derived events, and cursor together.
pub(crate) struct JournalWorker2<P> {
    db: db2::Db,
    projector: P,
    clock: Arc<dyn Clock>,
}

impl<P> JournalWorker2<P> {
    pub(crate) fn new(db: db2::Db, projector: P, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            projector,
            clock,
        }
    }
}

impl<P: Projector2> EventWorker for JournalWorker2<P> {
    fn id(&self) -> WorkerId {
        self.projector.id().into()
    }

    fn interests(&self) -> EventInterests {
        self.projector.interests()
    }

    async fn react(&mut self, _trigger: Trigger) -> WorkerResult<Reaction> {
        let processor_id = self.projector.id();
        let interests = self.projector.interests();
        let (recorded, cursor, event_count) = self
            .db
            .with_write_tx(async |tx| -> WorkerResult<_> {
                let batch = ReadInputBatch::<P::Input>::read(tx, processor_id, interests).await?;
                let produced = self.projector.project_batch(tx, batch.inputs).await?;
                let mut recorded = RecordedEvents::with_capacity(produced.len());
                for event in produced {
                    recorded.extend(tx.record_event(event, self.clock.now()).await?);
                }
                tx.advance_cursor(&batch.scanned_cursor).await?;
                Ok((recorded, batch.scanned_cursor, batch.event_count))
            })
            .await?;
        debug!(
            worker = processor_id.as_str(),
            event_count,
            cursor_position = ?cursor.position(),
            "registry journal worker advanced"
        );
        Ok(Reaction::done(recorded))
    }
}
