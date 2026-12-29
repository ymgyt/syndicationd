use toasty::Model;

/// Last journal position scanned by a processor.
#[derive(Debug, Model)]
#[table = "event_cursor"]
pub(crate) struct EventCursor {
    #[key]
    processor: String,
    pub(crate) position: i64,
}
