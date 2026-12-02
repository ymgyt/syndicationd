use std::{fmt, str::FromStr};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use synd_feed::types::TimelineName;
use uuid::Uuid;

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
    CelText, EvaluationError, Filter, FilterCompileError, FilterCompiler, FilterContext,
    FilterExpression,
};
pub(crate) use handler::TimelineHandler;
pub use projection::{TimelineProj, TimelineProjInput};
pub use selection::{EntryMemberships, FilterContexts, MembershipChange, SelectionEntries};

/// A subscriber's named timeline and the filter that determines its entries.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Timeline {
    pub id: TimelineId,
    pub subscriber_id: SubscriberId,
    pub name: TimelineName,
    /// Latest committed change to the entries on this timeline.
    pub last_seq: i64,
    #[sqlx(flatten)]
    pub filter: Filter,
    pub(crate) deleted_at: Option<DateTime<Utc>>,
}

impl Timeline {
    fn soft_delete(&mut self, deleted_at: DateTime<Utc>) -> TimelineDeletedEvent {
        self.deleted_at = Some(deleted_at);
        TimelineDeletedEvent {
            timeline_id: self.id,
            subscriber_id: self.subscriber_id.clone(),
        }
    }
}

/// Stable identity of a timeline, independent of its name.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type, derive_more::From,
)]
#[sqlx(transparent)]
pub struct TimelineId(Uuid);

impl TimelineId {
    fn generate() -> Self {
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
