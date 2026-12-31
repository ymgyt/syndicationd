use std::collections::HashSet;

use synd_domain::{EntryId, feed::FeedInner};
use thiserror::Error;

use super::{FeedId, FeedSource};
use crate::entry::Changes;

/// Atomic state transition derived from one accepted feed observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedUpdate {
    pub(super) source: FeedSource,
    pub(super) feed_id: FeedId,
    pub(super) inner: FeedInner,
    pub(super) membership: Vec<EntryId>,
    pub(super) preserve_membership: HashSet<EntryId>,
    pub(super) entry_changes: Changes,
}

impl FeedUpdate {
    pub(crate) fn source(&self) -> &FeedSource {
        &self.source
    }

    pub(crate) fn feed_id(&self) -> FeedId {
        self.feed_id
    }

    pub(crate) fn inner(&self) -> &FeedInner {
        &self.inner
    }

    pub(crate) fn membership(&self) -> &[EntryId] {
        &self.membership
    }

    /// IDs whose existing membership must survive a conflicting observation.
    pub(crate) fn preserve_membership(&self) -> &HashSet<EntryId> {
        &self.preserve_membership
    }

    pub(crate) fn entry_changes(&self) -> &Changes {
        &self.entry_changes
    }
}

/// Deterministic failure while deciding an accepted feed observation.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FeedUpdateError {
    #[error("stored entry ID differs from the observed entry ID")]
    EntryIdMismatch,
    #[error("stored entry belongs to a different feed")]
    FeedIdMismatch,
}
