pub use synd_domain::timeline::TimelineId;
use synd_domain::timeline::{Filter, TimelineName};

mod create;
mod handler;
mod projection;
pub mod query;
mod selection;
mod update;

pub use crate::command::UpdateTimelineCommand;
pub use create::CreateParams;
pub(crate) use handler::TimelineHandler;
pub use projection::{TimelineProj, TimelineProjInput};
pub use selection::{
    EntryMemberships, FilterContext, FilterContexts, MembershipChange, SelectionEntries,
};

/// A named timeline and the filter that determines its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    pub id: TimelineId,
    pub name: TimelineName,
    /// Latest committed change to the entries on this timeline.
    pub last_seq: i64,
    pub filter: Filter,
}
