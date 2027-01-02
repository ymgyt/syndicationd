pub use domain::{Timeline, TimelineId};

mod handler;
mod projection;
pub mod query;
mod selection;

pub(crate) use handler::TimelineHandler;
pub use projection::{TimelineProj, TimelineProjInput};
pub use selection::{
    EntryMemberships, FilterContext, FilterContexts, MembershipChange, SelectionEntries,
};
