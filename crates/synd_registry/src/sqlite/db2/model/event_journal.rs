use toasty::{Json, Model, stmt::Timestamp};

use crate::event::Event;

/// A recorded event.
#[derive(Debug, Model)]
#[table = "event_journal"]
#[index(event_type, position)]
pub(crate) struct EventJournal {
    #[key]
    #[auto]
    position: i64,
    event_type: String,
    occurred_at: Timestamp,
    #[column("payload_json", type = text)]
    payload: Json<Event>,
}
