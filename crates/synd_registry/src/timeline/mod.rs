pub use synd_domain::{Timeline, TimelineId};

mod create;
mod handler;
mod projection;
pub mod query;
mod selection;

pub use crate::command::UpdateTimelineCommand;
pub use create::CreateParams;
pub(crate) use handler::TimelineHandler;
pub use projection::{TimelineProj, TimelineProjInput};
pub use selection::{
    EntryMemberships, FilterContext, FilterContexts, MembershipChange, SelectionEntries,
};
