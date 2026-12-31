/// The event receiver is registered and the client can now fetch missed changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventsReady {
    pub subscriber_id: String,
}
