use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

mod pipeline;
mod projection;
pub mod query;
mod source;
mod update;

pub use projection::FeedProj;
pub(crate) use source::FeedSource;
pub use update::{FeedUpdate, FeedUpdateError};

/// Stable identity of a registered feed, shared by all its subscribers.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type, derive_more::From,
)]
#[sqlx(transparent)]
pub struct FeedId(Uuid);

impl FeedId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    pub(crate) fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl fmt::Display for FeedId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
