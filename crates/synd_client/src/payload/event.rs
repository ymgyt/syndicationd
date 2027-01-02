use domain::event::Event;
use serde::Deserialize;

/// Messages received on the GraphQL event stream.
#[derive(Deserialize)]
#[serde(tag = "__typename")]
pub(crate) enum Message {
    Protocol {
        protocol_kind: protocol::event::ProtocolKind,
    },
    Event(Event),
}
