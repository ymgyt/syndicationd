use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use synd_domain::{Entry, EntryId, feed::FeedUrl};
use tracing::warn;

use super::{Timeline, TimelineId};
use crate::{
    cel::{CelCompiler, CelProgram, FilterCompileError},
    journal::{EntryChangedEvent, EntryDiscoveredEvent},
};

mod evaluation;
pub use evaluation::FilterContext;

pub type FilterContexts = HashMap<FeedUrl, FilterContext>;
pub type SelectionEntries = HashMap<EntryId, (FeedUrl, Entry)>;
pub type EntryMemberships = HashMap<EntryId, HashSet<TimelineId>>;

/// Selects membership for one catalog entry in its feed's timelines.
pub(super) struct EntrySelection<'a> {
    pub feed_url: &'a FeedUrl,
    pub entry_id: &'a EntryId,
    revision: EntryRevision,
}

impl<'a> From<&'a EntryDiscoveredEvent> for EntrySelection<'a> {
    fn from(event: &'a EntryDiscoveredEvent) -> Self {
        Self {
            feed_url: &event.feed_url,
            entry_id: &event.entry_id,
            revision: EntryRevision::Discovered,
        }
    }
}

impl<'a> From<&'a EntryChangedEvent> for EntrySelection<'a> {
    fn from(event: &'a EntryChangedEvent) -> Self {
        Self {
            feed_url: &event.feed_url,
            entry_id: &event.entry_id,
            revision: EntryRevision::Changed,
        }
    }
}

impl<'a> EntrySelection<'a> {
    pub(super) fn existing(feed_url: &'a FeedUrl, entry_id: &'a EntryId) -> Self {
        Self {
            feed_url,
            entry_id,
            revision: EntryRevision::Existing,
        }
    }

    pub(super) fn changes(
        &self,
        context: &SelectionContext<'_>,
        present: &HashSet<TimelineId>,
    ) -> Vec<MembershipChange> {
        let mut changes = Vec::new();
        let Some(entry) = context.entry(self.feed_url, self.entry_id) else {
            return changes;
        };
        let Some(ctx) = context.subscriptions.get(self.feed_url) else {
            return changes;
        };
        for timeline in context.timelines {
            let id = timeline.timeline_id;
            let matched = match timeline.filter(ctx, entry) {
                Ok(matched) => matched,
                Err(error) => {
                    warn!(%error, entry_id = %self.entry_id, timeline_id = %id, "skipping timeline filter for entry");
                    continue;
                }
            };
            if let Some(change) = self.revision.change(id, present.contains(&id), matched) {
                changes.push(change);
            }
        }
        changes
    }
}

/// Entries and the timeline rules visible through each subscription.
pub(super) struct SelectionContext<'a> {
    entries: SelectionEntries,
    subscriptions: FilterContexts,
    timelines: &'a [TimelineSelection],
}

/// Evaluates the membership rule of one timeline for a batch of entries.
pub(super) struct TimelineSelection {
    timeline_id: TimelineId,
    program: Arc<CelProgram>,
}

impl TimelineSelection {
    pub(super) async fn prepare(
        timeline: &Timeline,
        compiler: &CelCompiler,
    ) -> Result<Self, FilterCompileError> {
        let program = compiler
            .compile(timeline.attrs().filter.expression())
            .await?;
        Ok(Self {
            timeline_id: timeline.id(),
            program,
        })
    }
}

impl<'a> SelectionContext<'a> {
    pub(super) fn new(
        entries: SelectionEntries,
        subscriptions: FilterContexts,
        timelines: &'a [TimelineSelection],
    ) -> Self {
        Self {
            entries,
            subscriptions,
            timelines,
        }
    }

    fn entry(&self, feed: &FeedUrl, id: &EntryId) -> Option<&Entry> {
        let (source, entry) = self.entries.get(id)?;
        (source == feed).then_some(entry)
    }
}

#[derive(Clone, Copy)]
enum EntryRevision {
    Existing,
    Discovered,
    Changed,
}

impl EntryRevision {
    fn change(
        self,
        timeline: TimelineId,
        present: bool,
        matched: bool,
    ) -> Option<MembershipChange> {
        match (matched, present, self) {
            (true, false, _) | (true, true, Self::Changed) => {
                Some(MembershipChange::Upsert(timeline))
            }
            (false, true, _) => Some(MembershipChange::Remove(timeline)),
            _ => None,
        }
    }
}

/// Change to persist for one entry at a new timeline sequence number.
#[derive(Clone, Copy)]
pub enum MembershipChange {
    Upsert(TimelineId),
    Remove(TimelineId),
}

impl MembershipChange {
    pub(super) fn timeline_id(self) -> TimelineId {
        match self {
            Self::Upsert(id) | Self::Remove(id) => id,
        }
    }

    pub(crate) fn apply_to(self, present: &mut HashSet<TimelineId>) {
        match self {
            Self::Upsert(id) => present.insert(id),
            Self::Remove(id) => present.remove(&id),
        };
    }
}
