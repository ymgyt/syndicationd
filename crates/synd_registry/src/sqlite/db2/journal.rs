use toasty::stmt::in_list;

use super::{
    Transaction,
    model::{self, view::EventJournalView},
};
use crate::{
    RegistryDbError, RegistryDbResult,
    event::{EventCursor, EventInterests, EventJournal, EventReadBatch, EventType, ProcessorId},
};

impl EventJournal for Transaction<'_> {
    async fn find_cursor(&mut self, processor: ProcessorId) -> RegistryDbResult<EventCursor> {
        let stored = model::EventCursor::filter_by_processor(processor.as_str())
            .first()
            .exec(&mut self.inner)
            .await?;
        match stored {
            Some(stored) => {
                EventCursor::at(processor, stored.position).map_err(RegistryDbError::permanent)
            }
            None => Ok(EventCursor::initial(processor)),
        }
    }

    async fn read_after(
        &mut self,
        cursor: &EventCursor,
        interests: EventInterests,
    ) -> RegistryDbResult<EventReadBatch> {
        type J = EventJournalView;
        let after = cursor.position().as_i64();
        let unread = J::filter(J::fields().position().gt(after));
        let end = unread
            .clone()
            .order_by(J::fields().position().desc())
            .select(J::fields().position())
            .first()
            .exec(&mut self.inner)
            .await?
            .unwrap_or(after);
        let scanned =
            EventCursor::at(cursor.processor(), end).map_err(RegistryDbError::permanent)?;
        if end == after || interests.types().is_empty() {
            return Ok(EventReadBatch::empty(scanned));
        }

        let types = interests
            .types()
            .iter()
            .copied()
            .map(<EventType as Into<&'static str>>::into)
            .collect::<Vec<_>>();
        let events = unread
            .filter(J::fields().position().le(end))
            .filter(in_list(J::fields().event_type(), types))
            .order_by(J::fields().position().asc())
            .exec(&mut self.inner)
            .await?;
        Ok(EventReadBatch::new(
            events.into_iter().map(Into::into).collect(),
            scanned,
        ))
    }

    async fn advance_cursor(&mut self, cursor: &EventCursor) -> RegistryDbResult<()> {
        model::EventCursor::upsert_by_processor(cursor.processor().as_str())
            .position(cursor.position().as_i64())
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }
}
