use chrono::{DateTime, Utc};
use toasty::Json;
use toasty::stmt::{IntoExpr, Timestamp, in_list};
use tracing::error;

use super::{Transaction, model};
use crate::{
    RegistryDbError, RegistryDbResult,
    event::{
        Event, EventCursor, EventEncoding, EventEncodingResult, EventInterests, EventJournal,
        EventReadBatch, EventType, JournaledEvent, ProcessorId, RecordedEvents,
    },
};

/// Read the payload as text so a decode error affects only this row.
struct StoredEvent {
    position: i64,
    event_type: String,
    occurred_at: Timestamp,
    payload_json: String,
}

impl StoredEvent {
    fn decode(&self) -> EventEncodingResult<JournaledEvent> {
        let event = Event::decode(&self.event_type, &self.payload_json)?;
        Ok(JournaledEvent::new(
            event,
            model::utc_datetime(self.occurred_at),
        ))
    }
}

impl Transaction<'_> {
    pub(crate) async fn record_event(
        &mut self,
        event: impl Into<Event>,
        occurred_at: DateTime<Utc>,
    ) -> RegistryDbResult<RecordedEvents> {
        let event = event.into();
        let event_type = event.event_type();
        model::EventJournal::create()
            .event_type(Into::<&'static str>::into(event_type))
            .occurred_at(model::db_timestamp(occurred_at)?)
            .payload(Json(event))
            .exec(&mut self.inner)
            .await?;
        Ok(RecordedEvents::new(vec![event_type]))
    }
}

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
        type J = model::EventJournal;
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
        let rows = unread
            .filter(J::fields().position().le(end))
            .filter(in_list(J::fields().event_type(), types))
            .order_by(J::fields().position().asc())
            .select((
                J::fields().position(),
                J::fields().event_type(),
                J::fields().occurred_at(),
                J::fields().payload().into_expr().cast::<String>(),
            ))
            .exec(&mut self.inner)
            .await?;
        let mut events = Vec::with_capacity(rows.len());
        for (position, event_type, occurred_at, payload_json) in rows {
            let row = StoredEvent {
                position,
                event_type,
                occurred_at,
                payload_json,
            };
            match row.decode() {
                Ok(event) => events.push(event),
                Err(err) => error!(
                    processor = cursor.processor().as_str(),
                    position = row.position,
                    event_type = %row.event_type,
                    error = %err,
                    "skipping incompatible journal event"
                ),
            }
        }
        Ok(EventReadBatch::new(events, scanned))
    }

    async fn advance_cursor(&mut self, cursor: &EventCursor) -> RegistryDbResult<()> {
        model::EventCursor::upsert_by_processor(cursor.processor().as_str())
            .position(cursor.position().as_i64())
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }
}
