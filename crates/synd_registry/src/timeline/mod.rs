use jiff::Timestamp;
pub use synd_domain::timeline::TimelineId;
use synd_domain::timeline::TimelineName;

mod create;
mod filter;
mod handler;
mod projection;
pub mod query;
mod selection;
mod update;

pub use crate::command::UpdateTimelineCommand;
use crate::{SubscriberId, event::TimelineDeletedEvent};
pub use create::CreateParams;
pub use filter::{
    EvaluationError, Filter, FilterCompileError, FilterCompiler, FilterContext, FilterExpression,
};
pub(crate) use handler::TimelineHandler;
pub use projection::{TimelineProj, TimelineProjInput};
pub use selection::{EntryMemberships, FilterContexts, MembershipChange, SelectionEntries};

/// A subscriber's named timeline and the filter that determines its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    pub id: TimelineId,
    pub subscriber_id: SubscriberId,
    pub name: TimelineName,
    /// Latest committed change to the entries on this timeline.
    pub last_seq: i64,
    pub filter: Filter,
    pub(crate) deleted_at: Option<Timestamp>,
}

impl Timeline {
    fn soft_delete(&mut self, deleted_at: Timestamp) -> TimelineDeletedEvent {
        self.deleted_at = Some(deleted_at);
        TimelineDeletedEvent {
            timeline_id: self.id,
            subscriber_id: self.subscriber_id.clone(),
        }
    }
}
