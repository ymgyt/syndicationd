use toasty::{Json, Model, stmt::Timestamp};

use crate::event::Event;

/// A recorded event. SQLite derives the event type from the JSON payload.
#[derive(Debug, Model)]
#[table = "event_journal"]
pub(crate) struct EventJournalEntry {
    #[key]
    #[auto]
    position: i64,
    occurred_at: Timestamp,
    #[column("payload_json", type = text)]
    payload: Json<Event>,
}
