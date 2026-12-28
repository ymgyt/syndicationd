use toasty::{Json, Model, stmt::Timestamp};

use super::utc_datetime;
use crate::event::{Event, JournaledEvent};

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

impl From<EventJournal> for JournaledEvent {
    fn from(row: EventJournal) -> Self {
        Self::new(row.payload.0, utc_datetime(row.occurred_at))
    }
}
