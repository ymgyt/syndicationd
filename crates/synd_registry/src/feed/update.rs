use std::collections::HashSet;

use domain::{EntryId, feed::FeedInner};
use thiserror::Error;

use super::{FeedId, FeedSource};
use crate::{
    entry::{Change, Changes},
    journal::{EntryChangedEvent, EntryDiscoveredEvent, InternalEvent},
};

/// Atomic state transition derived from one accepted feed observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedUpdate {
    pub(crate) source: FeedSource,
    pub(crate) feed_id: FeedId,
    pub(crate) inner: FeedInner,
    pub(crate) membership: Vec<EntryId>,
    pub(crate) preserve_membership: HashSet<EntryId>,
    pub(crate) entry_changes: Changes,
}

/// Deterministic failure while deciding an accepted feed observation.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FeedUpdateError {
    #[error("stored entry ID differs from the observed entry ID")]
    EntryIdMismatch,
    #[error("stored entry belongs to a different feed")]
    FeedIdMismatch,
}

impl FeedUpdate {
    pub(super) fn events(&self) -> Vec<InternalEvent> {
        self.entry_changes
            .iter()
            .map(|change| {
                let url = self.source.feed_url.clone();
                let id = *change.entry().id();
                match change {
                    Change::Discovered(_) => {
                        InternalEvent::new(self.source.seen_at, EntryDiscoveredEvent::new(url, id))
                    }
                    Change::Changed(_) => {
                        InternalEvent::new(self.source.seen_at, EntryChangedEvent::new(url, id))
                    }
                }
            })
            .collect()
    }
}
