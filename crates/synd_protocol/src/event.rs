use serde::Deserialize;

/// Control messages on the event stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Message {
    /// The event receiver is registered and the client can now fetch missed changes.
    EventsReady,
}
