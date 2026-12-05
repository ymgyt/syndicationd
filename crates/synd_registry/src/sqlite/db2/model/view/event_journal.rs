use toasty::{Json, Model, stmt::Timestamp};

use crate::{
    event::{Event, JournaledEvent},
    sqlite::db2::model::utc_datetime,
};

/// Read side of the event journal, including SQLite's generated event type.
#[derive(Debug, Model)]
#[table = "event_journal_read"]
pub(crate) struct EventJournalView {
    #[key]
    position: i64,
    event_type: String,
    occurred_at: Timestamp,
    #[column("payload_json", type = text)]
    payload: Json<Event>,
}

impl From<EventJournalView> for JournaledEvent {
    fn from(row: EventJournalView) -> Self {
        Self::new(row.payload.0, utc_datetime(row.occurred_at))
    }
}
