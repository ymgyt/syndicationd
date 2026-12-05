use std::future::Future;

use chrono::{DateTime, Utc};
use thiserror::Error;

use crate::{
    error::RegistryDbResult,
    event::{Event, EventInterests, EventType, ProcessorId},
};

/// Transactional event journal append operation used by `EventRecorder`.
pub trait EventJournalAppend {
    /// Records that the event happened in the current transaction.
    fn append_event(
        &mut self,
        event: Event,
        occurred_at: DateTime<Utc>,
    ) -> impl Future<Output = RegistryDbResult<EventType>> + Send;
}

/// Transactional event journal read and cursor operations.
pub trait EventJournal {
    /// Reads interested entries after the supplied cursor in the current transaction.
    fn read_after(
        &mut self,
        cursor: &EventCursor,
        interests: EventInterests,
    ) -> impl Future<Output = RegistryDbResult<EventReadBatch>> + Send;

    /// Loads the cursor for a processor, or `EventCursor::initial()` for a new processor.
    fn find_cursor(
        &mut self,
        processor: ProcessorId,
    ) -> impl Future<Output = RegistryDbResult<EventCursor>> + Send;

    /// Saves the scanned cursor returned by `read_after` in the same transaction.
    fn advance_cursor(
        &mut self,
        cursor: &EventCursor,
    ) -> impl Future<Output = RegistryDbResult<()>> + Send;
}

/// A batch of journal entries selected for one processor.
///
/// `events` contains only entries the processor should handle. `scanned_cursor`
/// marks the journal position that was inspected, including entries that did
/// not belong to the processor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventReadBatch {
    events: Vec<JournaledEvent>,
    scanned_cursor: EventCursor,
}

impl EventReadBatch {
    pub fn new(events: Vec<JournaledEvent>, scanned_cursor: EventCursor) -> Self {
        Self {
            events,
            scanned_cursor,
        }
    }

    pub fn empty(scanned_cursor: EventCursor) -> Self {
        Self::new(Vec::new(), scanned_cursor)
    }

    pub fn events(&self) -> &[JournaledEvent] {
        &self.events
    }

    pub fn into_events(self) -> Vec<JournaledEvent> {
        self.events
    }

    pub fn scanned_cursor(&self) -> &EventCursor {
        &self.scanned_cursor
    }
}

/// A registry event returned from the journal with its recorded time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournaledEvent {
    event: Event,
    occurred_at: DateTime<Utc>,
}

impl JournaledEvent {
    pub fn new(event: Event, occurred_at: DateTime<Utc>) -> Self {
        Self { event, occurred_at }
    }

    pub fn event(&self) -> &Event {
        &self.event
    }

    pub fn occurred_at(&self) -> DateTime<Utc> {
        self.occurred_at
    }

    pub fn into_event(self) -> Event {
        self.event
    }
}

/// A processor's read cursor in the event journal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EventCursor {
    processor: ProcessorId,
    position: EventCursorPos,
}

impl EventCursor {
    pub fn initial(processor: ProcessorId) -> Self {
        Self {
            processor,
            position: EventCursorPos::Initial,
        }
    }

    pub fn at(processor: ProcessorId, position: i64) -> Result<Self, InvalidCursorPosition> {
        if position < 0 {
            return Err(InvalidCursorPosition(position));
        }
        Ok(Self {
            processor,
            position: EventCursorPos::Position(position),
        })
    }

    pub fn processor(&self) -> ProcessorId {
        self.processor
    }

    pub fn position(&self) -> &EventCursorPos {
        &self.position
    }
}

/// A position in the event journal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EventCursorPos {
    Initial,
    Position(i64),
}

impl EventCursorPos {
    pub fn as_i64(&self) -> i64 {
        match self {
            Self::Initial => 0,
            Self::Position(position) => *position,
        }
    }
}

#[derive(Debug, Error)]
#[error("event cursor position must be non-negative: {0}")]
pub struct InvalidCursorPosition(i64);
