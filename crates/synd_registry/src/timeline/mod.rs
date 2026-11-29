use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use synd_feed::types::TimelineName;
use uuid::Uuid;

mod filter;
mod handler;
mod projection;
pub mod query;
mod selection;
mod update;

pub use crate::command::UpdateTimelineCommand;
pub use filter::{
    CompiledFilter, EvaluationError, Filter, FilterCompileError, FilterCompiler, FilterContext,
    FilterExpression,
};
pub(crate) use handler::TimelineHandler;
pub use projection::{TimelineProj, TimelineProjInput};
pub use selection::{
    EntryMemberships, FilterContexts, MembershipChange, SelectionEntries, SubscriberTimeline,
};

/// A subscriber's named timeline and the filter that determines its entries.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Timeline {
    pub id: TimelineId,
    pub name: TimelineName,
    /// Latest committed change to the entries on this timeline.
    pub last_seq: i64,
    #[sqlx(flatten)]
    pub filter: Filter,
}

/// Stable identity of a timeline, independent of its name.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type, derive_more::From,
)]
#[sqlx(transparent)]
pub struct TimelineId(Uuid);

impl TimelineId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::new_v4())
    }

    pub(crate) fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl fmt::Display for TimelineId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for TimelineId {
    type Err = uuid::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value.parse().map(Self)
    }
}
