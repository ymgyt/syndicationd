use stdx::time::Time;
use toasty::{Json, Model};

use crate::journal::InternalEventKind;

/// A recorded event.
#[derive(Debug, Model)]
#[table = "event_journal"]
#[index(event_type, position)]
pub(crate) struct EventJournal {
    #[key]
    #[auto]
    position: i64,
    event_type: String,
    occurred_at: Time,
    #[column("payload_json", type = text)]
    payload: Json<InternalEventKind>,
}
