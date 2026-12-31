use std::collections::HashSet;

use jiff::Timestamp;
use synd_domain::{FeedId, feed::FeedUrl};
use tracing::warn;

use super::{
    EntryMemberships, Timeline, TimelineId,
    selection::{EntrySelection, SelectionContext, SelectionTimeline},
};
use crate::{
    cel::FilterCompiler,
    event::{
        EntryChangedEvent, EntryDiscoveredEvent, Event, EventInput, EventType, InputBatch,
        Processor, ProcessorError, ProcessorId, ProcessorResult, Projector, RegistryEvent,
        SubscribedEvent, TimelineChangedEvent, TimelineCreatedEvent, TimelineDeletedEvent,
        TimelineUpdatedEvent, UnsubscribedEvent,
    },
    sqlite::Transaction,
    subscription::SubscriberId,
};

/// Event input used to project timeline state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineProjInput {
    TimelineCreated(TimelineCreatedEvent),
    TimelineUpdated(TimelineUpdatedEvent),
    TimelineDeleted(TimelineDeletedEvent),
    Subscribed(SubscribedEvent),
    Unsubscribed(UnsubscribedEvent),
    EntryDiscovered(EntryDiscoveredEvent),
    EntryChanged(EntryChangedEvent),
}

impl EventInput for TimelineProjInput {
    const INTERESTS: &'static [EventType] = &[
        TimelineCreatedEvent::TYPE,
        TimelineUpdatedEvent::TYPE,
        TimelineDeletedEvent::TYPE,
        SubscribedEvent::TYPE,
        UnsubscribedEvent::TYPE,
        EntryDiscoveredEvent::TYPE,
        EntryChangedEvent::TYPE,
    ];

    fn from_event(event: Event, _occurred_at: Timestamp) -> ProcessorResult<Self> {
        match event {
            Event::TimelineCreated(event) => Ok(Self::TimelineCreated(event)),
            Event::TimelineUpdated(event) => Ok(Self::TimelineUpdated(event)),
            Event::TimelineDeleted(event) => Ok(Self::TimelineDeleted(event)),
            Event::Subscribed(event) => Ok(Self::Subscribed(event)),
            Event::Unsubscribed(event) => Ok(Self::Unsubscribed(event)),
            Event::EntryDiscovered(event) => Ok(Self::EntryDiscovered(event)),
            Event::EntryChanged(event) => Ok(Self::EntryChanged(event)),
            event => Err(ProcessorError::unexpected_input(
                "timeline projection event",
                &event,
            )),
        }
    }
}

/// Updates timeline membership from timeline, subscription, and entry events.
#[derive(Clone, Default)]
pub struct TimelineProj {
    compiler: FilterCompiler,
}

impl std::fmt::Debug for TimelineProj {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimelineProj").finish_non_exhaustive()
    }
}

impl TimelineProj {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn with_compiler(compiler: FilterCompiler) -> Self {
        Self { compiler }
    }

    async fn reevaluate_timeline(
        &self,
        tx: &mut Transaction<'_>,
        timeline_id: TimelineId,
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        let Some(timeline) = tx.find_timeline(timeline_id).await? else {
            return Ok(());
        };
        let timelines = self.compile_timelines([timeline]).await;
        if timelines.is_empty() {
            return Ok(());
        }

        let catalog = tx.subscribed_entry_ids().await?;
        let entries = catalog
            .iter()
            .map(|(feed, id)| EntrySelection::existing(feed, id));
        self.project_existing_entries(tx, entries, &timelines, invalidations)
            .await
    }

    async fn catchup_subscription(
        &self,
        tx: &mut Transaction<'_>,
        feed_id: FeedId,
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        let timelines = self.compile_timelines(tx.all_timelines().await?).await;
        if timelines.is_empty() {
            return Ok(());
        }

        let feed_url = tx.get_feed_url(feed_id).await?;
        let snapshot = tx.snapshot_entry_ids(feed_id).await?;
        let entries = snapshot
            .iter()
            .map(|id| EntrySelection::existing(&feed_url, id));
        self.project_existing_entries(tx, entries, &timelines, invalidations)
            .await
    }

    async fn project_existing_entries<'a>(
        &self,
        tx: &mut Transaction<'_>,
        mut entries: impl Iterator<Item = EntrySelection<'a>>,
        timelines: &[SelectionTimeline],
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        // Bound the number of full entry documents loaded at once during catch-up.
        const CATCHUP_BATCH_SIZE: usize = 256;
        loop {
            let batch: Vec<_> = entries.by_ref().take(CATCHUP_BATCH_SIZE).collect();
            if batch.is_empty() {
                return Ok(());
            }
            self.project_entries(tx, &batch, timelines, invalidations)
                .await?;
        }
    }

    async fn remove_unsubscribed_entries(
        tx: &mut Transaction<'_>,
        feed_id: FeedId,
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        let feed_url = tx.get_feed_url(feed_id).await?;
        let changed = tx
            .with_savepoint(async |tx| tx.apply_feed_unsubscribed(feed_id).await)
            .await?;
        for (_, timeline_id) in changed {
            invalidations.mark(timeline_id, &feed_url);
        }
        Ok(())
    }

    async fn project_entry_events(
        &self,
        tx: &mut Transaction<'_>,
        entries: &[EntrySelection<'_>],
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        let timelines = self.compile_timelines(tx.all_timelines().await?).await;
        self.project_entries(tx, entries, &timelines, invalidations)
            .await
    }

    async fn project_entries(
        &self,
        tx: &mut Transaction<'_>,
        entries: &[EntrySelection<'_>],
        timelines: &[SelectionTimeline],
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        let (context, mut memberships) = Self::prepare_selection(tx, entries, timelines).await?;
        for entry in entries {
            let present = memberships.entry(*entry.entry_id).or_default();
            match Self::project_entry(tx, entry, &context, present).await {
                Ok(affected_timelines) => {
                    for (_, timeline_id) in affected_timelines {
                        invalidations.mark(timeline_id, entry.feed_url);
                    }
                }
                Err(error) => error.skip_permanent(self.id(), "entry")?,
            }
        }
        Ok(())
    }

    async fn prepare_selection<'a>(
        tx: &mut Transaction<'_>,
        entries: &[EntrySelection<'_>],
        timelines: &'a [SelectionTimeline],
    ) -> ProcessorResult<(SelectionContext<'a>, EntryMemberships)> {
        let (feeds, ids): (HashSet<_>, HashSet<_>) = entries
            .iter()
            .map(|entry| (entry.feed_url, entry.entry_id))
            .unzip();
        let feeds: Vec<_> = feeds.into_iter().cloned().collect();
        let ids: Vec<_> = ids.into_iter().copied().collect();

        let subscriptions = tx.find_filter_contexts(&feeds).await?;
        let articles = tx.find_selection_entries(&ids).await?;
        let memberships = tx.find_entry_memberships(&ids).await?;
        Ok((
            SelectionContext::new(articles, subscriptions, timelines),
            memberships,
        ))
    }

    async fn compile_timelines(
        &self,
        timelines: impl IntoIterator<Item = Timeline>,
    ) -> Vec<SelectionTimeline> {
        let mut compiled = Vec::new();
        for timeline in timelines {
            let id = timeline.id;
            match self.compiler.compile(timeline.filter.expression()).await {
                Ok(filter) => {
                    compiled.push(SelectionTimeline {
                        id,
                        subscriber_id: timeline.subscriber_id,
                        filter,
                    });
                }
                Err(error) => warn!(%error, timeline_id = %id, "skipping invalid timeline filter"),
            }
        }
        compiled
    }

    async fn project_entry(
        tx: &mut Transaction<'_>,
        entry: &EntrySelection<'_>,
        context: &SelectionContext<'_>,
        present: &mut HashSet<TimelineId>,
    ) -> ProcessorResult<Vec<(SubscriberId, TimelineId)>> {
        let (changes, affected_timelines) = entry.changes(context, present);
        if changes.is_empty() {
            return Ok(affected_timelines);
        }
        // A skipped entry must leave every affected timeline at its previous sequence.
        tx.with_savepoint(async |tx| tx.apply_membership_changes(entry.entry_id, &changes).await)
            .await?;
        for change in changes {
            change.apply_to(present);
        }
        Ok(affected_timelines)
    }
}

impl Processor for TimelineProj {
    fn id(&self) -> ProcessorId {
        ProcessorId::TimelineProjection
    }

    type Input = TimelineProjInput;
}

impl Projector for TimelineProj {
    async fn project(
        &mut self,
        tx: &mut Transaction<'_>,
        input: Self::Input,
    ) -> ProcessorResult<Vec<Event>> {
        self.project_batch(tx, InputBatch::new(vec![input])).await
    }

    async fn project_batch(
        &mut self,
        tx: &mut Transaction<'_>,
        batch: InputBatch<Self::Input>,
    ) -> ProcessorResult<Vec<Event>> {
        let inputs = batch.into_inputs();
        let mut invalidations = TimelineInvalidations::default();
        for update in MembershipUpdate::from_batch(&inputs) {
            let result = match update {
                MembershipUpdate::Entries(entries) => {
                    self.project_entry_events(tx, &entries, &mut invalidations)
                        .await
                }
                MembershipUpdate::ReevaluateTimeline(timeline_id) => {
                    self.reevaluate_timeline(tx, timeline_id, &mut invalidations)
                        .await
                }
                MembershipUpdate::HardDeleteTimeline(timeline_id) => {
                    // Both deletes and the journal cursor must commit together.
                    tx.hard_delete_timeline(timeline_id).await?;
                    Ok(())
                }
                MembershipUpdate::Subscribed(sub) => {
                    self.catchup_subscription(tx, sub, &mut invalidations).await
                }
                MembershipUpdate::Unsubscribed(sub) => {
                    Self::remove_unsubscribed_entries(tx, sub, &mut invalidations).await
                }
            };
            if let Err(error) = result {
                error.skip_permanent(self.id(), "membership update")?;
            }
        }
        Ok(invalidations.into_events())
    }
}

/// Consecutive entries share a snapshot of membership up to the next lifecycle event.
enum MembershipUpdate<'a> {
    Entries(Vec<EntrySelection<'a>>),
    ReevaluateTimeline(TimelineId),
    HardDeleteTimeline(TimelineId),
    Subscribed(FeedId),
    Unsubscribed(FeedId),
}

impl<'a> MembershipUpdate<'a> {
    fn from_batch(inputs: &'a [TimelineProjInput]) -> Vec<Self> {
        let mut updates = Vec::new();
        for input in inputs {
            let entry = match input {
                TimelineProjInput::EntryDiscovered(event) => EntrySelection::from(event),
                TimelineProjInput::EntryChanged(event) => EntrySelection::from(event),
                TimelineProjInput::TimelineCreated(event) => {
                    updates.push(Self::ReevaluateTimeline(event.timeline_id));
                    continue;
                }
                TimelineProjInput::TimelineUpdated(event) => {
                    if event.filter.is_some() {
                        updates.push(Self::ReevaluateTimeline(event.timeline_id));
                    }
                    continue;
                }
                TimelineProjInput::TimelineDeleted(event) => {
                    updates.push(Self::HardDeleteTimeline(event.timeline_id));
                    continue;
                }
                TimelineProjInput::Subscribed(event) => {
                    updates.push(Self::Subscribed(event.feed_id));
                    continue;
                }
                TimelineProjInput::Unsubscribed(event) => {
                    updates.push(Self::Unsubscribed(event.feed_id));
                    continue;
                }
            };
            match updates.last_mut() {
                Some(Self::Entries(entries)) => entries.push(entry),
                _ => updates.push(Self::Entries(vec![entry])),
            }
        }
        updates
    }
}

/// Coalesced timeline changes produced by one projection batch.
#[derive(Default)]
struct TimelineInvalidations {
    affected_feeds: Vec<FeedUrl>,
    affected_timeline_ids: Vec<TimelineId>,
}

impl TimelineInvalidations {
    fn mark(&mut self, timeline_id: TimelineId, feed_url: &FeedUrl) {
        if !self.affected_timeline_ids.contains(&timeline_id) {
            self.affected_timeline_ids.push(timeline_id);
        }
        if !self.affected_feeds.contains(feed_url) {
            self.affected_feeds.push(feed_url.clone());
        }
    }

    fn into_events(self) -> Vec<Event> {
        if self.affected_timeline_ids.is_empty() {
            return Vec::new();
        }
        vec![TimelineChangedEvent::new(self.affected_feeds, self.affected_timeline_ids).into()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_timeline_changes_emit_no_events() {
        assert!(TimelineInvalidations::default().into_events().is_empty());
    }

    #[test]
    fn timeline_invalidations_coalesce_feeds_and_timelines_per_batch() {
        let feed_a = FeedUrl::parse("https://example.com/a.xml").unwrap();
        let feed_b = FeedUrl::parse("https://example.com/b.xml").unwrap();
        let a = TimelineId::generate();
        let b = TimelineId::generate();
        let mut invalidations = TimelineInvalidations::default();
        invalidations.mark(a, &feed_a);
        invalidations.mark(b, &feed_a);
        invalidations.mark(a, &feed_b);

        let events = invalidations.into_events();
        let [Event::TimelineChanged(event)] = events.as_slice() else {
            panic!("expected one timeline changed event");
        };
        assert_eq!(event.affected_feeds, [feed_a, feed_b]);
        assert_eq!(event.affected_timeline_ids, [a, b]);
    }
}
