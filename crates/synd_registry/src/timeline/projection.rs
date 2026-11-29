use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use synd_feed::types::FeedUrl;
use tracing::{info, warn};

use super::{
    EntryMemberships, FilterCompiler, SubscriberTimeline, TimelineId,
    query::TimelinesQuery,
    selection::{EntrySelection, SelectionContext, SelectionTimeline},
};
use crate::{
    db::{FeedRegistryDb, TimelineDb},
    event::{
        EntryChangedEvent, EntryDiscoveredEvent, Event, EventInput, EventType, FeedSubscribedEvent,
        FeedUnsubscribedEvent, InputBatch, Processor, ProcessorError, ProcessorId, ProcessorResult,
        Projector, RegistryEvent, TimelineChangedEvent, TimelineCreatedEvent, TimelineUpdatedEvent,
    },
    subscription::{SubscriberId, SubscriptionKey},
};

/// Event input used to project timeline state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineProjInput {
    TimelineCreated(TimelineCreatedEvent),
    TimelineUpdated(TimelineUpdatedEvent),
    FeedSubscribed(FeedSubscribedEvent),
    FeedUnsubscribed(FeedUnsubscribedEvent),
    EntryDiscovered(EntryDiscoveredEvent),
    EntryChanged(EntryChangedEvent),
}

impl EventInput for TimelineProjInput {
    const INTERESTS: &'static [EventType] = &[
        TimelineCreatedEvent::TYPE,
        TimelineUpdatedEvent::TYPE,
        FeedSubscribedEvent::TYPE,
        FeedUnsubscribedEvent::TYPE,
        EntryDiscoveredEvent::TYPE,
        EntryChangedEvent::TYPE,
    ];

    fn from_event(event: Event, _occurred_at: DateTime<Utc>) -> ProcessorResult<Self> {
        match event {
            Event::TimelineCreated(event) => Ok(Self::TimelineCreated(event)),
            Event::TimelineUpdated(event) => Ok(Self::TimelineUpdated(event)),
            Event::FeedSubscribed(event) => Ok(Self::FeedSubscribed(event)),
            Event::FeedUnsubscribed(event) => Ok(Self::FeedUnsubscribed(event)),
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
        tx: &mut impl TimelineDb,
        subscriber_id: &SubscriberId,
        timeline_id: TimelineId,
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        let Some(timeline) = tx.load_timeline(subscriber_id, timeline_id).await? else {
            return Ok(());
        };
        let timelines = self
            .compile_timelines([SubscriberTimeline {
                subscriber_id: subscriber_id.clone(),
                timeline,
            }])
            .await;
        if timelines.is_empty() {
            return Ok(());
        }

        let catalog = tx.subscribed_entry_ids(subscriber_id).await?;
        let entries = catalog
            .iter()
            .map(|(feed, id)| EntrySelection::existing(feed, id));
        self.project_existing_entries(tx, entries, &timelines, invalidations)
            .await
    }

    async fn catchup_subscription(
        &self,
        tx: &mut impl TimelineDb,
        sub: &SubscriptionKey,
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        let timelines = tx
            .list_timelines(TimelinesQuery {
                subscriber_id: sub.subscriber_id.clone(),
            })
            .await?;
        let timelines = self
            .compile_timelines(timelines.into_iter().map(|timeline| SubscriberTimeline {
                subscriber_id: sub.subscriber_id.clone(),
                timeline,
            }))
            .await;
        if timelines.is_empty() {
            return Ok(());
        }

        let snapshot = tx.snapshot_entry_ids(&sub.feed_url).await?;
        let entries = snapshot
            .iter()
            .map(|id| EntrySelection::existing(&sub.feed_url, id));
        self.project_existing_entries(tx, entries, &timelines, invalidations)
            .await
    }

    async fn project_existing_entries<'a>(
        &self,
        tx: &mut impl TimelineDb,
        mut entries: impl Iterator<Item = EntrySelection<'a>>,
        timelines: &HashMap<SubscriberId, Vec<SelectionTimeline>>,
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
        tx: &mut impl TimelineDb,
        sub: &SubscriptionKey,
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        for timeline_id in tx.apply_feed_unsubscribed(sub).await? {
            invalidations.mark(sub.subscriber_id.clone(), timeline_id, sub.feed_url.clone());
        }
        Ok(())
    }

    async fn project_entry_events(
        &self,
        tx: &mut impl TimelineDb,
        entries: &[EntrySelection<'_>],
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        let timelines = self.compile_timelines(tx.all_timelines().await?).await;
        self.project_entries(tx, entries, &timelines, invalidations)
            .await
    }

    async fn project_entries(
        &self,
        tx: &mut impl TimelineDb,
        entries: &[EntrySelection<'_>],
        timelines: &HashMap<SubscriberId, Vec<SelectionTimeline>>,
        invalidations: &mut TimelineInvalidations,
    ) -> ProcessorResult<()> {
        let (context, mut memberships) = Self::prepare_selection(tx, entries, timelines).await?;
        for entry in entries {
            let present = memberships.entry(entry.entry_id.clone()).or_default();
            match Self::project_entry(tx, entry, &context, present).await {
                Ok(affected_timelines) => {
                    for (subscriber_id, timeline_id) in affected_timelines {
                        invalidations.mark(subscriber_id, timeline_id, entry.feed_url.clone());
                    }
                }
                Err(error) => error.skip_permanent(self.id(), "entry")?,
            }
        }
        Ok(())
    }

    async fn prepare_selection(
        tx: &mut impl TimelineDb,
        entries: &[EntrySelection<'_>],
        timelines: &HashMap<SubscriberId, Vec<SelectionTimeline>>,
    ) -> ProcessorResult<(SelectionContext, EntryMemberships)> {
        let (feeds, ids): (HashSet<_>, HashSet<_>) = entries
            .iter()
            .map(|entry| (entry.feed_url, entry.entry_id))
            .unzip();
        let feeds: Vec<_> = feeds.into_iter().cloned().collect();
        let ids: Vec<_> = ids.into_iter().cloned().collect();

        let subscriptions = tx.load_filter_contexts(&feeds).await?;
        let articles = tx.load_selection_entries(&ids).await?;
        let memberships = tx.load_entry_memberships(&ids).await?;
        Ok((
            SelectionContext::new(articles, subscriptions, timelines),
            memberships,
        ))
    }

    async fn compile_timelines(
        &self,
        timelines: impl IntoIterator<Item = SubscriberTimeline>,
    ) -> HashMap<SubscriberId, Vec<SelectionTimeline>> {
        let mut by_subscriber: HashMap<_, Vec<_>> = HashMap::new();
        for stored in timelines {
            let id = stored.timeline.id;
            match self
                .compiler
                .compile(&stored.timeline.filter.expression)
                .await
            {
                Ok(filter) => {
                    let subscriber_id = stored.subscriber_id;
                    by_subscriber
                        .entry(subscriber_id.clone())
                        .or_default()
                        .push(SelectionTimeline {
                            id,
                            subscriber_id,
                            filter,
                        });
                }
                Err(error) => warn!(%error, timeline_id = %id, "skipping invalid timeline filter"),
            }
        }
        by_subscriber
    }

    async fn project_entry(
        tx: &mut impl TimelineDb,
        entry: &EntrySelection<'_>,
        context: &SelectionContext,
        present: &mut HashSet<TimelineId>,
    ) -> ProcessorResult<Vec<(SubscriberId, TimelineId)>> {
        let (changes, affected_timelines) = entry.changes(context, present);
        if changes.is_empty() {
            return Ok(affected_timelines);
        }
        tx.apply_membership_changes(entry.entry_id, &changes)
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

impl<S> Projector<S> for TimelineProj
where
    S: FeedRegistryDb,
    for<'tx> S::Tx<'tx>: TimelineDb + Send,
{
    async fn project(
        &mut self,
        tx: &mut S::Tx<'_>,
        input: Self::Input,
    ) -> ProcessorResult<Vec<Event>> {
        <Self as Projector<S>>::project_batch(self, tx, InputBatch::new(vec![input])).await
    }

    async fn project_batch(
        &mut self,
        tx: &mut S::Tx<'_>,
        batch: InputBatch<Self::Input>,
    ) -> ProcessorResult<Vec<Event>> {
        let inputs = batch.into_inputs();
        let mut invalidations = TimelineInvalidations::empty();
        for update in MembershipUpdate::from_batch(&inputs) {
            let result = match update {
                MembershipUpdate::Entries(entries) => {
                    self.project_entry_events(tx, &entries, &mut invalidations)
                        .await
                }
                MembershipUpdate::ReevaluateTimeline {
                    subscriber_id,
                    timeline_id,
                } => {
                    self.reevaluate_timeline(tx, subscriber_id, timeline_id, &mut invalidations)
                        .await
                }
                MembershipUpdate::FeedSubscribed(sub) => {
                    self.catchup_subscription(tx, sub, &mut invalidations).await
                }
                MembershipUpdate::FeedUnsubscribed(sub) => {
                    Self::remove_unsubscribed_entries(tx, sub, &mut invalidations).await
                }
            };
            if let Err(error) = result {
                error.skip_permanent(self.id(), "membership update")?;
            }
        }
        invalidations.log_changes();
        Ok(invalidations.into_events())
    }
}

/// Consecutive entries share a snapshot of membership up to the next lifecycle event.
enum MembershipUpdate<'a> {
    Entries(Vec<EntrySelection<'a>>),
    ReevaluateTimeline {
        subscriber_id: &'a SubscriberId,
        timeline_id: TimelineId,
    },
    FeedSubscribed(&'a SubscriptionKey),
    FeedUnsubscribed(&'a SubscriptionKey),
}

impl<'a> MembershipUpdate<'a> {
    fn from_batch(inputs: &'a [TimelineProjInput]) -> Vec<Self> {
        let mut updates = Vec::new();
        for input in inputs {
            let entry = match input {
                TimelineProjInput::EntryDiscovered(event) => EntrySelection::from(event),
                TimelineProjInput::EntryChanged(event) => EntrySelection::from(event),
                TimelineProjInput::TimelineCreated(event) => {
                    updates.push(Self::ReevaluateTimeline {
                        subscriber_id: &event.subscriber_id,
                        timeline_id: event.timeline_id,
                    });
                    continue;
                }
                TimelineProjInput::TimelineUpdated(event) => {
                    if event.filter.is_some() {
                        updates.push(Self::ReevaluateTimeline {
                            subscriber_id: &event.subscriber_id,
                            timeline_id: event.timeline_id,
                        });
                    }
                    continue;
                }
                TimelineProjInput::FeedSubscribed(event) => {
                    updates.push(Self::FeedSubscribed(&event.subscription));
                    continue;
                }
                TimelineProjInput::FeedUnsubscribed(event) => {
                    updates.push(Self::FeedUnsubscribed(&event.subscription));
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
#[derive(Debug, Clone, PartialEq, Eq)]
struct TimelineInvalidations {
    changes: Vec<TimelineInvalidation>,
}

impl TimelineInvalidations {
    fn empty() -> Self {
        Self {
            changes: Vec::new(),
        }
    }

    fn mark(&mut self, subscriber_id: SubscriberId, timeline_id: TimelineId, feed_url: FeedUrl) {
        if let Some(change) = self
            .changes
            .iter_mut()
            .find(|change| change.subscriber_id == subscriber_id)
        {
            if !change.affected_timeline_ids.contains(&timeline_id) {
                change.affected_timeline_ids.push(timeline_id);
            }
            if !change.affected_feeds.contains(&feed_url) {
                change.affected_feeds.push(feed_url);
            }
            return;
        }
        self.changes.push(TimelineInvalidation {
            subscriber_id,
            affected_feeds: vec![feed_url],
            affected_timeline_ids: vec![timeline_id],
        });
    }

    fn into_events(self) -> Vec<Event> {
        self.changes
            .into_iter()
            .map(|change| {
                TimelineChangedEvent::new(
                    change.subscriber_id,
                    change.affected_feeds,
                    change.affected_timeline_ids,
                )
                .into()
            })
            .collect()
    }

    fn log_changes(&self) {
        for change in &self.changes {
            info!(
                subscriber_id = change.subscriber_id.as_str(),
                affected_feeds = change.affected_feeds.len(),
                "timeline changed"
            );
        }
    }
}

/// A timeline membership change grouped by affected feeds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TimelineInvalidation {
    subscriber_id: SubscriberId,
    affected_feeds: Vec<FeedUrl>,
    affected_timeline_ids: Vec<TimelineId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription::SubscriberId;

    #[test]
    fn timeline_invalidations_group_feeds_per_subscriber() {
        let subscriber_a = SubscriberId::new("reader-a");
        let subscriber_b = SubscriberId::new("reader-b");
        let feed_a = FeedUrl::parse("https://example.com/a.xml").unwrap();
        let feed_b = FeedUrl::parse("https://example.com/b.xml").unwrap();

        let mut invalidations = TimelineInvalidations::empty();
        let (a1, a2, b) = (
            TimelineId::generate(),
            TimelineId::generate(),
            TimelineId::generate(),
        );
        invalidations.mark(subscriber_a.clone(), a1, feed_a.clone());
        invalidations.mark(subscriber_a.clone(), a2, feed_a.clone());
        invalidations.mark(subscriber_a.clone(), a1, feed_a.clone());
        invalidations.mark(subscriber_b.clone(), b, feed_b.clone());

        let events = invalidations.into_events();
        assert_eq!(events.len(), 2);
        let Event::TimelineChanged(event_a) = &events[0] else {
            panic!("expected timeline changed event");
        };
        let Event::TimelineChanged(event_b) = &events[1] else {
            panic!("expected timeline changed event");
        };
        assert_eq!(event_a.subscriber_id, subscriber_a);
        assert_eq!(event_a.affected_feeds, vec![feed_a]);
        assert_eq!(event_a.affected_timeline_ids, [a1, a2]);
        assert_eq!(event_b.affected_timeline_ids, [b]);
        assert_eq!(event_b.subscriber_id, subscriber_b);
        assert_eq!(event_b.affected_feeds, vec![feed_b]);
    }
}
