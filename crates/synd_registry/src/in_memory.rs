#![allow(
    clippy::unused_async_trait_impl,
    reason = "in-memory transactions implement the same async traits as the persistent backend"
)]

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use chrono::{DateTime, Utc};
use synd_feed::{
    entry::{EntryId, SyndEntry},
    types::{FeedMeta, FeedUrl, TimelineName},
};
use tokio::sync::{Mutex, MutexGuard};

use crate::{
    crawl::{
        blob::{BlobRef, PutBlobCommand},
        due::CrawlDueInput,
        state::{CrawlState, LastCrawlResult, UpsertCrawlStateCommand},
        target_list::{CrawlTarget, CrawlTargetState, FeedSubscriptions, SubscriptionPolicy},
    },
    db::{
        BlobDb, CommitTx, CrawlStateDb, CrawlTargetDb, FeedDb, FeedRegistryDb,
        InsertTimelineOutcome, SubscriptionDb, TimelineDb,
    },
    entry::{Entries, SubscribedEntry},
    error::{FeedRegistryError, RegistryDbError, RegistryDbResult},
    event::{
        Event, EventCursor, EventCursorPos, EventInterests, EventJournal, EventJournalAppend,
        EventType, JournaledEvent, ProcessorId, TimelineCreatedEvent,
    },
    feed::FeedUpdate,
    query::{
        FeedEntriesPage, PageIteratorExt, Subscriptions, SubscriptionsQuery, TimelineChange,
        TimelineChangeIteratorExt, TimelineChangesPage, TimelineChangesQuery, TimelineEntriesPage,
        TimelineEntriesQuery, TimelineEntry, TimelineEntryCursor, TimelinesQuery,
    },
    subscription::{FeedSubscriptionAttrs, SubscriberId, Subscription, SubscriptionKey},
    timeline::{
        EntryMemberships, FilterContext, FilterContexts, MembershipChange, SelectionEntries,
        SubscriberTimeline, Timeline, TimelineId,
    },
};

/// Mutable registry state held by the in-memory adapter.
#[derive(Debug, Clone, Default)]
struct InMemoryState {
    journal: Vec<InMemoryJournalEntry>,
    cursors: HashMap<ProcessorId, i64>,
    subscriptions: HashMap<SubscriptionKeyParts, Subscription>,
    crawl_targets: HashMap<String, CrawlTarget>,
    manual_requests: HashMap<String, DateTime<Utc>>,
    crawl_states: HashMap<String, CrawlState>,
    timelines: HashMap<TimelineId, SubscriberTimeline>,
    /// The last sequence per entry survives removal so a client can read its tombstone.
    timeline_entries: HashMap<TimelineId, BTreeMap<EntryId, InMemoryTimelineEntry>>,
    feeds: InMemoryFeeds,
    blobs: HashMap<i64, Vec<u8>>,
    next_blob_pk: i64,
}

#[derive(Debug, Clone, Copy)]
struct InMemoryTimelineEntry {
    seq: i64,
    removed: bool,
}

impl InMemoryState {
    fn owned_timeline(&self, id: TimelineId, subscriber: &SubscriberId) -> Option<&Timeline> {
        self.timelines
            .get(&id)
            .filter(|t| &t.subscriber_id == subscriber)
            .map(|t| &t.timeline)
    }

    fn visible_entry(&self, id: &EntryId, subscriber: &SubscriberId) -> Option<TimelineEntry> {
        let stored = self.feeds.entries.get(id)?;
        let subscription = self
            .subscriptions
            .get(&SubscriptionKeyParts::new(subscriber, &stored.feed_url))?;
        Some(TimelineEntry {
            cursor: TimelineEntryCursor::new(stored.entry.order_key().as_datetime(), id.clone()),
            subscribed_entry: SubscribedEntry {
                entry: stored.entry.entry().clone(),
                feed_meta: self.feeds.meta.get(&stored.feed_url)?.clone(),
                subscription_labels: subscription.labels.clone(),
            },
        })
    }

    fn list_timelines(&self, subscriber_id: &SubscriberId) -> Vec<Timeline> {
        let mut timelines: Vec<_> = self
            .timelines
            .values()
            .filter(|stored| &stored.subscriber_id == subscriber_id)
            .map(|stored| stored.timeline.clone())
            .collect();
        timelines.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        timelines
    }

    fn timeline_named(
        &self,
        subscriber_id: &SubscriberId,
        name: &TimelineName,
    ) -> Option<&Timeline> {
        self.timelines
            .values()
            .find(|stored| &stored.subscriber_id == subscriber_id && &stored.timeline.name == name)
            .map(|stored| &stored.timeline)
    }
}

impl From<&TimelineCreatedEvent> for SubscriberTimeline {
    fn from(event: &TimelineCreatedEvent) -> Self {
        Self {
            subscriber_id: event.subscriber_id.clone(),
            timeline: Timeline {
                id: event.timeline_id,
                name: event.name.clone(),
                last_seq: 0,
                filter: event.filter.clone(),
            },
        }
    }
}

/// Current feed state owned by the in-memory `FeedDb` adapter.
#[derive(Debug, Clone, Default)]
struct InMemoryFeeds {
    meta: HashMap<FeedUrl, FeedMeta>,
    entries: HashMap<EntryId, StoredEntry>,
    membership: HashMap<FeedUrl, Vec<EntryId>>,
}

#[derive(Debug, Clone)]
struct StoredEntry {
    feed_url: FeedUrl,
    entry: SyndEntry,
}

impl InMemoryFeeds {
    fn load_entries(&self, entry_ids: &[EntryId]) -> Entries {
        entry_ids
            .iter()
            .filter_map(|entry_id| {
                self.entries
                    .get(entry_id)
                    .map(|stored| stored.entry.clone())
            })
            .collect()
    }

    fn apply(&mut self, update: &FeedUpdate) {
        let feed_url = update.source().feed_url.clone();
        for change in update.entry_changes() {
            let entry = change.entry();
            self.entries.insert(
                entry.entry().id().clone(),
                StoredEntry {
                    feed_url: feed_url.clone(),
                    entry: entry.clone(),
                },
            );
        }
        self.meta.insert(feed_url.clone(), update.meta().clone());
        let membership = self.membership.entry(feed_url).or_default();
        membership.retain(|id| update.preserve_membership().contains(id));
        membership.extend_from_slice(update.membership());
    }

    fn current_entries(
        &self,
        feed_url: &FeedUrl,
        first: usize,
    ) -> RegistryDbResult<FeedEntriesPage> {
        let mut entries = self
            .membership
            .get(feed_url)
            .into_iter()
            .flatten()
            .map(|entry_id| {
                self.entries
                    .get(entry_id)
                    .map(|stored| &stored.entry)
                    .ok_or_else(|| {
                        RegistryDbError::invariant(format!("feed entry not found: {entry_id}"))
                    })
            })
            .collect::<RegistryDbResult<Vec<_>>>()?;
        entries.sort_by(|left, right| {
            right
                .order_key()
                .as_datetime()
                .cmp(&left.order_key().as_datetime())
                .then_with(|| right.entry().id().cmp(left.entry().id()))
        });
        FeedEntriesPage::from_rows(
            entries.into_iter().map(|entry| Ok(entry.entry().clone())),
            first,
        )
    }
}

/// Hashable subscription identity used by in-memory maps.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SubscriptionKeyParts {
    subscriber_id: String,
    feed_url: String,
}

impl SubscriptionKeyParts {
    fn new(subscriber_id: &SubscriberId, feed_url: &FeedUrl) -> Self {
        Self {
            subscriber_id: subscriber_id.as_str().to_owned(),
            feed_url: feed_url.as_str().to_owned(),
        }
    }
}

/// Journal row stored by the in-memory adapter.
#[derive(Debug, Clone)]
struct InMemoryJournalEntry {
    position: i64,
    event_type: EventType,
    event: Event,
    occurred_at: DateTime<Utc>,
}

/// In-memory registry adapter for orchestration tests that should not exercise SQL semantics.
#[derive(Debug, Clone, Default)]
pub struct InMemoryFeedRegistryDb {
    state: Arc<Mutex<InMemoryState>>,
}

impl InMemoryFeedRegistryDb {
    pub fn new() -> Self {
        Self::default()
    }
}

impl FeedRegistryDb for InMemoryFeedRegistryDb {
    type Tx<'a> = InMemoryRegistryTx<'a>;

    async fn begin(&self) -> Result<Self::Tx<'_>, RegistryDbError> {
        let guard = self.state.lock().await;
        let state = guard.clone();
        Ok(InMemoryRegistryTx { guard, state })
    }

    async fn load_crawl_state(&self, feed_url: &FeedUrl) -> RegistryDbResult<Option<CrawlState>> {
        let state = self.state.lock().await;
        Ok(state.crawl_states.get(feed_url.as_str()).cloned())
    }

    async fn list_crawl_due_inputs(&self) -> RegistryDbResult<Vec<CrawlDueInput>> {
        let state = self.state.lock().await;
        let mut inputs = state
            .crawl_targets
            .values()
            .filter_map(|target| state.crawl_due_input(target))
            .collect::<Vec<_>>();
        inputs.sort_by(|a, b| a.feed_url.as_str().cmp(b.feed_url.as_str()));
        Ok(inputs)
    }

    async fn list_last_crawl_results(
        &self,
        feed_urls: &[FeedUrl],
    ) -> RegistryDbResult<HashMap<FeedUrl, LastCrawlResult>> {
        let state = self.state.lock().await;
        Ok(feed_urls
            .iter()
            .filter_map(|url| state.crawl_states.get(url.as_str()))
            .map(|crawl| (crawl.feed_url.clone(), crawl.last.clone()))
            .collect())
    }

    async fn list_feed_metadata(
        &self,
        feed_urls: &[FeedUrl],
    ) -> RegistryDbResult<HashMap<FeedUrl, FeedMeta>> {
        let state = self.state.lock().await;
        Ok(feed_urls
            .iter()
            .filter_map(|url| state.feeds.meta.get_key_value(url))
            .map(|(url, meta)| (url.clone(), meta.clone()))
            .collect())
    }

    async fn list_feed_entries(
        &self,
        feed_urls: &[FeedUrl],
        limit_per_feed: usize,
    ) -> RegistryDbResult<HashMap<FeedUrl, FeedEntriesPage>> {
        let state = self.state.lock().await;
        feed_urls
            .iter()
            .map(|url| {
                Ok((
                    url.clone(),
                    state.feeds.current_entries(url, limit_per_feed)?,
                ))
            })
            .collect()
    }

    async fn list_timelines(&self, query: TimelinesQuery) -> RegistryDbResult<Vec<Timeline>> {
        Ok(self.state.lock().await.list_timelines(&query.subscriber_id))
    }

    async fn load_timeline(
        &self,
        subscriber_id: &SubscriberId,
        timeline_id: TimelineId,
    ) -> RegistryDbResult<Option<Timeline>> {
        let state = self.state.lock().await;
        Ok(state.owned_timeline(timeline_id, subscriber_id).cloned())
    }

    async fn list_timeline_entries(
        &self,
        query: TimelineEntriesQuery,
    ) -> RegistryDbResult<TimelineEntriesPage> {
        let state = self.state.lock().await;
        if state
            .owned_timeline(query.timeline_id, &query.subscriber_id)
            .is_none()
        {
            return Ok(TimelineEntriesPage::default());
        }
        let mut entries: Vec<_> = state
            .timeline_entries
            .get(&query.timeline_id)
            .into_iter()
            .flatten()
            .filter(|(_, row)| !row.removed)
            .filter_map(|(id, _)| state.visible_entry(id, &query.subscriber_id))
            .filter(|entry| {
                query
                    .since
                    .is_none_or(|since| entry.cursor.order_time() >= since)
                    && query
                        .until
                        .is_none_or(|until| entry.cursor.order_time() < until)
                    && query
                        .after
                        .as_ref()
                        .is_none_or(|after| entry.cursor < *after)
            })
            .collect();
        entries.sort_unstable_by(|a, b| b.cursor.cmp(&a.cursor));
        entries
            .into_iter()
            .map(Ok)
            .collect_page(query.first, |entry| entry.cursor.clone())
    }

    async fn list_timeline_changes(
        &self,
        query: TimelineChangesQuery,
    ) -> RegistryDbResult<TimelineChangesPage> {
        let state = self.state.lock().await;
        let Some(timeline) = state.owned_timeline(query.timeline_id, &query.subscriber_id) else {
            return Ok(TimelineChangesPage::default());
        };
        let mut rows: Vec<_> = state
            .timeline_entries
            .get(&query.timeline_id)
            .into_iter()
            .flatten()
            .filter(|(_, row)| row.seq > query.since)
            .collect();
        rows.sort_unstable_by_key(|(_, row)| row.seq);
        rows.into_iter()
            .map(|(id, row)| {
                let change = if !row.removed
                    && let Some(entry) = state.visible_entry(id, &query.subscriber_id)
                {
                    TimelineChange::Upsert(Box::new(entry))
                } else {
                    TimelineChange::Remove {
                        entry_id: id.clone(),
                    }
                };
                (row.seq, Ok(change))
            })
            .collect_changes(&query, timeline.last_seq)
    }

    async fn list_subscriptions(
        &self,
        query: SubscriptionsQuery,
    ) -> RegistryDbResult<Subscriptions> {
        let mut subscriptions = self
            .state
            .lock()
            .await
            .subscriptions
            .values()
            .filter(|subscription| subscription.subscriber_id == query.subscriber_id)
            .filter(|subscription| {
                query
                    .after
                    .as_ref()
                    .is_none_or(|after| &subscription.feed_url > after)
            })
            .cloned()
            .collect::<Vec<_>>();
        subscriptions.sort_by(|a, b| a.feed_url.cmp(&b.feed_url));
        subscriptions
            .into_iter()
            .map(Ok)
            .collect_page(query.first, |sub| sub.feed_url.clone())
    }
}

/// Snapshot transaction handle for `InMemoryFeedRegistryDb`.
#[derive(Debug)]
pub struct InMemoryRegistryTx<'a> {
    guard: MutexGuard<'a, InMemoryState>,
    state: InMemoryState,
}

impl CommitTx for InMemoryRegistryTx<'_> {
    async fn commit(mut self) -> RegistryDbResult<()> {
        *self.guard = std::mem::take(&mut self.state);
        Ok(())
    }
}

impl EventJournalAppend for InMemoryRegistryTx<'_> {
    async fn append_event(
        &mut self,
        event: Event,
        occurred_at: DateTime<Utc>,
    ) -> RegistryDbResult<EventType> {
        let event_type = event.event_type();
        let state = &mut self.state;
        let position = i64::try_from(state.journal.len())
            .map_err(|_| RegistryDbError::invariant("event journal position overflow"))?
            .saturating_add(1);
        state.journal.push(InMemoryJournalEntry {
            position,
            event_type,
            event,
            occurred_at,
        });
        Ok(event_type)
    }
}

impl EventJournal for InMemoryRegistryTx<'_> {
    async fn read_after(
        &mut self,
        cursor: &EventCursor,
        interests: EventInterests,
    ) -> RegistryDbResult<crate::event::EventReadBatch> {
        let position = cursor_position(cursor.position())?;
        let state = &self.state;
        let scanned_position = state
            .journal
            .iter()
            .filter(|entry| entry.position > position)
            .map(|entry| entry.position)
            .max()
            .unwrap_or(position);
        let scanned_cursor = EventCursor::at(
            cursor.processor(),
            EventCursorPos::position(scanned_position.to_string()),
        );
        if interests.types().is_empty() || scanned_position <= position {
            return Ok(crate::event::EventReadBatch::empty(scanned_cursor));
        }

        let events = state
            .journal
            .iter()
            .filter(|entry| {
                entry.position > position
                    && entry.position <= scanned_position
                    && interests.contains(entry.event_type)
            })
            .map(|entry| JournaledEvent::new(entry.event.clone(), entry.occurred_at))
            .collect();

        Ok(crate::event::EventReadBatch::new(events, scanned_cursor))
    }

    async fn load_cursor(&mut self, processor: ProcessorId) -> RegistryDbResult<EventCursor> {
        let state = &self.state;
        let Some(position) = state.cursors.get(&processor).copied() else {
            return Ok(EventCursor::initial(processor));
        };
        Ok(EventCursor::at(
            processor,
            EventCursorPos::position(position.to_string()),
        ))
    }

    async fn advance_cursor(&mut self, cursor: &EventCursor) -> RegistryDbResult<()> {
        let position = cursor_position(cursor.position())?;
        let state = &mut self.state;
        let stored = state.cursors.entry(cursor.processor()).or_default();
        *stored = (*stored).max(position);
        Ok(())
    }
}

impl SubscriptionDb for InMemoryRegistryTx<'_> {
    async fn upsert_subscription(
        &mut self,
        subscription: &SubscriptionKey,
        attrs: FeedSubscriptionAttrs,
        now: DateTime<Utc>,
    ) -> RegistryDbResult<()> {
        let state = &mut self.state;
        let key = SubscriptionKeyParts::new(&subscription.subscriber_id, &subscription.feed_url);
        let subscribed_at = state
            .subscriptions
            .get(&key)
            .map_or(now, |subscription| subscription.subscribed_at);
        state.subscriptions.insert(
            key,
            Subscription {
                subscriber_id: subscription.subscriber_id.clone(),
                feed_url: subscription.feed_url.clone(),
                labels: attrs.labels,
                crawl_policy: attrs.crawl_policy,
                subscribed_at,
            },
        );
        Ok(())
    }

    async fn delete_subscription(
        &mut self,
        subscriber_id: &SubscriberId,
        feed_url: &FeedUrl,
    ) -> RegistryDbResult<()> {
        let state = &mut self.state;
        state
            .subscriptions
            .remove(&SubscriptionKeyParts::new(subscriber_id, feed_url));
        Ok(())
    }

    async fn has_subscription(
        &mut self,
        subscriber_id: &SubscriberId,
        feed_url: &FeedUrl,
    ) -> RegistryDbResult<bool> {
        let state = &self.state;
        Ok(state
            .subscriptions
            .contains_key(&SubscriptionKeyParts::new(subscriber_id, feed_url)))
    }

    async fn load_feed_subscriptions(
        &mut self,
        feed_url: &FeedUrl,
    ) -> RegistryDbResult<FeedSubscriptions> {
        let state = &self.state;
        let mut subscriptions = state
            .subscriptions
            .values()
            .filter(|subscription| subscription.feed_url == *feed_url)
            .map(|subscription| {
                SubscriptionPolicy::new(
                    SubscriptionKey::new(
                        subscription.subscriber_id.clone(),
                        subscription.feed_url.clone(),
                    ),
                    subscription.crawl_policy,
                )
            })
            .collect::<Vec<_>>();
        subscriptions.sort_by(|a, b| {
            a.subscription
                .subscriber_id
                .as_str()
                .cmp(b.subscription.subscriber_id.as_str())
        });
        Ok(FeedSubscriptions::new(feed_url.clone(), subscriptions))
    }
}

impl InMemoryState {
    fn crawl_due_input(&self, target: &CrawlTarget) -> Option<CrawlDueInput> {
        let CrawlTargetState::Active { effective_policy } = &target.state else {
            return None;
        };
        Some(CrawlDueInput {
            feed_url: target.feed_url.clone(),
            polling: effective_policy.polling,
            manual_requested_at: self.manual_requests.get(target.feed_url.as_str()).copied(),
            state: self.crawl_states.get(target.feed_url.as_str()).cloned(),
        })
    }
}

impl CrawlTargetDb for InMemoryRegistryTx<'_> {
    async fn upsert_target(&mut self, target: &CrawlTarget) -> RegistryDbResult<()> {
        let state = &mut self.state;
        state
            .crawl_targets
            .insert(target.feed_url.as_str().to_owned(), target.clone());
        Ok(())
    }

    async fn load_target(&mut self, feed_url: &FeedUrl) -> RegistryDbResult<Option<CrawlTarget>> {
        let state = &self.state;
        Ok(state.crawl_targets.get(feed_url.as_str()).cloned())
    }

    async fn load_crawl_due_input(
        &mut self,
        feed_url: &FeedUrl,
    ) -> RegistryDbResult<Option<CrawlDueInput>> {
        let state = &self.state;
        Ok(state
            .crawl_targets
            .get(feed_url.as_str())
            .and_then(|target| state.crawl_due_input(target)))
    }

    async fn set_manual_request(
        &mut self,
        feed_url: &FeedUrl,
        requested_at: DateTime<Utc>,
    ) -> RegistryDbResult<()> {
        let state = &mut self.state;
        state
            .manual_requests
            .entry(feed_url.as_str().to_owned())
            .or_insert(requested_at);
        Ok(())
    }

    async fn clear_manual_request(
        &mut self,
        feed_url: &FeedUrl,
        served_by_crawl_started_at: DateTime<Utc>,
    ) -> RegistryDbResult<()> {
        let state = &mut self.state;
        if state
            .manual_requests
            .get(feed_url.as_str())
            .is_some_and(|requested_at| *requested_at <= served_by_crawl_started_at)
        {
            state.manual_requests.remove(feed_url.as_str());
        }
        Ok(())
    }
}

impl BlobDb for InMemoryRegistryTx<'_> {
    async fn put_blob(&mut self, command: PutBlobCommand) -> RegistryDbResult<BlobRef> {
        let state = &mut self.state;
        state.next_blob_pk = state.next_blob_pk.saturating_add(1);
        let blob = BlobRef::new(state.next_blob_pk);
        state.blobs.insert(blob.pk(), command.bytes);
        Ok(blob)
    }

    async fn load_blob(&mut self, blob: BlobRef) -> RegistryDbResult<Vec<u8>> {
        let state = &self.state;
        state
            .blobs
            .get(&blob.pk())
            .cloned()
            .ok_or_else(|| RegistryDbError::invariant(format!("blob not found: {}", blob.pk())))
    }
}

impl CrawlStateDb for InMemoryRegistryTx<'_> {
    async fn upsert_crawl_state(
        &mut self,
        command: UpsertCrawlStateCommand,
    ) -> RegistryDbResult<()> {
        let state = &mut self.state;
        state.crawl_states.insert(
            command.feed_url.as_str().to_owned(),
            CrawlState {
                feed_url: command.feed_url,
                last: command.last,
                health: command.health,
                conditional: command.conditional,
            },
        );
        Ok(())
    }
}

impl FeedDb for InMemoryRegistryTx<'_> {
    async fn load_entries(&mut self, entry_ids: &[EntryId]) -> RegistryDbResult<Entries> {
        Ok(self.state.feeds.load_entries(entry_ids))
    }

    async fn apply_feed_update(&mut self, update: &FeedUpdate) -> RegistryDbResult<()> {
        self.state.feeds.apply(update);
        Ok(())
    }
}

impl TimelineDb for InMemoryRegistryTx<'_> {
    async fn load_timeline(
        &mut self,
        subscriber_id: &SubscriberId,
        timeline_id: TimelineId,
    ) -> RegistryDbResult<Option<Timeline>> {
        Ok(self
            .state
            .owned_timeline(timeline_id, subscriber_id)
            .cloned())
    }

    async fn save_timeline(
        &mut self,
        subscriber_id: &SubscriberId,
        timeline: &Timeline,
    ) -> Result<(), FeedRegistryError> {
        let name_in_use = self
            .state
            .timeline_named(subscriber_id, &timeline.name)
            .is_some_and(|other| other.id != timeline.id);
        let stored = self
            .state
            .timelines
            .get_mut(&timeline.id)
            .filter(|stored| &stored.subscriber_id == subscriber_id)
            .ok_or(FeedRegistryError::TimelineNotFound {
                timeline_id: timeline.id,
            })?;
        if name_in_use {
            return Err(FeedRegistryError::TimelineNameAlreadyExists {
                name: timeline.name.clone(),
            });
        }
        stored.timeline.name.clone_from(&timeline.name);
        stored.timeline.filter.clone_from(&timeline.filter);
        Ok(())
    }

    async fn list_timelines(&mut self, query: TimelinesQuery) -> RegistryDbResult<Vec<Timeline>> {
        Ok(self.state.list_timelines(&query.subscriber_id))
    }

    async fn insert_timeline(
        &mut self,
        timeline: &TimelineCreatedEvent,
    ) -> RegistryDbResult<InsertTimelineOutcome> {
        if self
            .state
            .timeline_named(&timeline.subscriber_id, &timeline.name)
            .is_some()
        {
            return Ok(InsertTimelineOutcome::NameAlreadyExists);
        }
        if self.state.timelines.contains_key(&timeline.timeline_id) {
            return Err(RegistryDbError::invariant("timeline ID already exists"));
        }
        self.state
            .timelines
            .insert(timeline.timeline_id, SubscriberTimeline::from(timeline));
        Ok(InsertTimelineOutcome::Inserted)
    }

    async fn subscribed_entry_ids(
        &mut self,
        subscriber_id: &SubscriberId,
    ) -> RegistryDbResult<Vec<(FeedUrl, EntryId)>> {
        let feeds: HashSet<_> = self
            .state
            .subscriptions
            .values()
            .filter(|sub| &sub.subscriber_id == subscriber_id)
            .map(|sub| &sub.feed_url)
            .collect();
        let mut entries: Vec<_> = self
            .state
            .feeds
            .entries
            .iter()
            .filter(|(_, stored)| feeds.contains(&stored.feed_url))
            .map(|(id, stored)| (stored.feed_url.clone(), id.clone()))
            .collect();
        entries.sort_unstable_by(|(left_feed, left_id), (right_feed, right_id)| {
            (left_feed.as_str(), left_id).cmp(&(right_feed.as_str(), right_id))
        });
        Ok(entries)
    }

    async fn snapshot_entry_ids(&mut self, feed_url: &FeedUrl) -> RegistryDbResult<Vec<EntryId>> {
        let mut ids = self
            .state
            .feeds
            .membership
            .get(feed_url)
            .cloned()
            .unwrap_or_default();
        ids.sort_unstable();
        Ok(ids)
    }

    async fn all_timelines(&mut self) -> RegistryDbResult<Vec<SubscriberTimeline>> {
        Ok(self.state.timelines.values().cloned().collect())
    }

    async fn load_filter_contexts(
        &mut self,
        feed_urls: &[FeedUrl],
    ) -> RegistryDbResult<FilterContexts> {
        let mut contexts = FilterContexts::new();
        for subscription in self
            .state
            .subscriptions
            .values()
            .filter(|sub| feed_urls.contains(&sub.feed_url))
        {
            contexts
                .entry(subscription.feed_url.clone())
                .or_default()
                .insert(
                    subscription.subscriber_id.clone(),
                    FilterContext {
                        labels: subscription.labels.clone(),
                    },
                );
        }
        Ok(contexts)
    }

    async fn load_selection_entries(
        &mut self,
        entry_ids: &[EntryId],
    ) -> RegistryDbResult<SelectionEntries> {
        Ok(entry_ids
            .iter()
            .filter_map(|id| {
                let stored = self.state.feeds.entries.get(id)?;
                Some((
                    id.clone(),
                    (stored.feed_url.clone(), stored.entry.entry().clone()),
                ))
            })
            .collect())
    }

    async fn load_entry_memberships(
        &mut self,
        entry_ids: &[EntryId],
    ) -> RegistryDbResult<EntryMemberships> {
        let mut memberships = EntryMemberships::new();
        for (timeline, rows) in &self.state.timeline_entries {
            for id in entry_ids {
                if rows.get(id).is_some_and(|row| !row.removed) {
                    memberships.entry(id.clone()).or_default().insert(*timeline);
                }
            }
        }
        Ok(memberships)
    }

    async fn apply_membership_changes(
        &mut self,
        entry_id: &EntryId,
        changes: &[MembershipChange],
    ) -> RegistryDbResult<()> {
        for change in changes {
            let (id, removed) = match change {
                MembershipChange::Upsert(id) => (id, false),
                MembershipChange::Remove(id) => (id, true),
            };
            let timeline = self
                .state
                .timelines
                .get_mut(id)
                .ok_or_else(|| RegistryDbError::invariant("timeline does not exist"))?;
            timeline.timeline.last_seq += 1;
            self.state.timeline_entries.entry(*id).or_default().insert(
                entry_id.clone(),
                InMemoryTimelineEntry {
                    seq: timeline.timeline.last_seq,
                    removed,
                },
            );
        }
        Ok(())
    }

    async fn apply_feed_unsubscribed(
        &mut self,
        subscription: &SubscriptionKey,
    ) -> RegistryDbResult<Vec<TimelineId>> {
        let mut changed = Vec::new();
        for timeline in self
            .state
            .timelines
            .values_mut()
            .filter(|t| t.subscriber_id == subscription.subscriber_id)
        {
            let Some(rows) = self.state.timeline_entries.get_mut(&timeline.timeline.id) else {
                continue;
            };
            let before = timeline.timeline.last_seq;
            for (id, row) in rows {
                if !row.removed
                    && self
                        .state
                        .feeds
                        .entries
                        .get(id)
                        .is_some_and(|entry| entry.feed_url == subscription.feed_url)
                {
                    timeline.timeline.last_seq += 1;
                    *row = InMemoryTimelineEntry {
                        seq: timeline.timeline.last_seq,
                        removed: true,
                    };
                }
            }
            if timeline.timeline.last_seq != before {
                changed.push(timeline.timeline.id);
            }
        }
        Ok(changed)
    }
}

fn cursor_position(position: &EventCursorPos) -> RegistryDbResult<i64> {
    match position {
        EventCursorPos::Initial => Ok(0),
        EventCursorPos::Position(position) => {
            let position = position.parse::<i64>().map_err(|err| {
                RegistryDbError::invariant(format!("invalid event cursor position: {err}"))
            })?;
            if position < 0 {
                return Err(RegistryDbError::invariant(format!(
                    "event cursor position must be non-negative: {position}"
                )));
            }
            Ok(position)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use chrono::{TimeZone, Utc};
    use synd_feed::entry::Entry;
    use synd_feed::types::SubscriptionLabels;
    use synd_support::time::Clock;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::{
        api::ApiEvent,
        command::{CreateTimelineCommand, SubscribeFeedCommand},
        config::{FeedRegistryConfig, FeedRegistryWorkerConfig},
        crawl::policy::{CrawlPolicy, PollingInterval},
        event::{FeedSubscribedEvent, RegistryEvent},
        registry::FeedRegistry,
        subscription::SubscribeOutcome,
    };

    fn test_occurred_at() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 8, 12, 0, 0).unwrap()
    }

    #[derive(Debug, Clone, Copy)]
    struct TestClock(DateTime<Utc>);

    impl Clock for TestClock {
        fn now(&self) -> DateTime<Utc> {
            self.0
        }
    }

    fn interval(seconds: u64) -> PollingInterval {
        PollingInterval::try_from(Duration::from_secs(seconds)).unwrap()
    }

    fn subscriber_id() -> SubscriberId {
        SubscriberId::new("reader")
    }

    fn feed_url(name: &str) -> FeedUrl {
        let url = format!("https://example.com/{name}.xml");
        FeedUrl::parse(&url).unwrap()
    }

    fn subscribe_command(name: &str, seconds: u64) -> SubscribeFeedCommand {
        SubscribeFeedCommand {
            subscriber_id: subscriber_id(),
            feed_url: feed_url(name),
            labels: SubscriptionLabels::default(),
            crawl_policy: Some(CrawlPolicy::interval(interval(seconds))),
        }
    }

    #[tokio::test]
    async fn request_crawl_rejects_unknown_feed() -> anyhow::Result<()> {
        let db = InMemoryFeedRegistryDb::new();
        let config = FeedRegistryConfig::default();
        let registry = FeedRegistry::builder(db, config)
            .with_clock(Arc::new(TestClock(test_occurred_at())))
            .build();

        let result = registry
            .request_crawl(crate::command::RequestCrawlCommand {
                feed_url: feed_url("request-crawl-unknown"),
            })
            .await;

        assert!(matches!(
            result,
            Err(crate::error::FeedRegistryError::CrawlRequestRejected(_))
        ));
        Ok(())
    }

    #[tokio::test]
    async fn subscribe_records_fact_event() -> anyhow::Result<()> {
        let db = InMemoryFeedRegistryDb::new();
        let config = FeedRegistryConfig::default();
        let registry = FeedRegistry::builder(db.clone(), config)
            .with_clock(Arc::new(TestClock(test_occurred_at())))
            .build();

        registry.subscribe(subscribe_command("event", 3600)).await?;

        let mut tx = db.begin().await?;
        let cursor = tx.load_cursor(ProcessorId::CrawlTargetProjection).await?;
        let batch = tx
            .read_after(&cursor, EventInterests::new([FeedSubscribedEvent::TYPE]))
            .await?;
        tx.commit().await?;

        assert_eq!(batch.events().len(), 1);
        assert_eq!(
            batch.events()[0].event().event_type(),
            FeedSubscribedEvent::TYPE
        );
        assert_eq!(batch.events()[0].occurred_at(), test_occurred_at());
        Ok(())
    }

    #[tokio::test]
    async fn runtime_subscribe_writes_subscription_immediately() -> anyhow::Result<()> {
        let db = InMemoryFeedRegistryDb::new();
        let ct = CancellationToken::new();
        let config = FeedRegistryConfig {
            workers: FeedRegistryWorkerConfig::with_poll_interval(Duration::from_millis(10)),
            ..FeedRegistryConfig::default()
        };
        let (registry, event_workers) = FeedRegistry::start(db, config, ct.clone());

        let output = registry
            .subscribe(subscribe_command("runtime-subscribe", 3600))
            .await?;
        let SubscribeOutcome::Subscribed(subscription) = output.outcome else {
            anyhow::bail!("unexpected subscribe outcome: {:?}", output.outcome);
        };
        assert_eq!(subscription.subscriber_id, subscriber_id());
        assert_eq!(subscription.feed_url, feed_url("runtime-subscribe"));

        let page = registry
            .list_subscriptions(SubscriptionsQuery {
                subscriber_id: subscriber_id(),
                after: None,
                first: 10,
            })
            .await?;

        assert_eq!(page.nodes.len(), 1);
        assert_eq!(page.nodes[0].feed_url, feed_url("runtime-subscribe"));

        ct.cancel();
        drop(event_workers);
        Ok(())
    }

    #[tokio::test]
    async fn runtime_subscribe_uses_default_crawl_policy_when_omitted() -> anyhow::Result<()> {
        let db = InMemoryFeedRegistryDb::new();
        let ct = CancellationToken::new();
        let default_crawl_policy = CrawlPolicy::interval(interval(600));
        let config = FeedRegistryConfig {
            default_crawl_policy,
            workers: FeedRegistryWorkerConfig::with_poll_interval(Duration::from_millis(10)),
            ..FeedRegistryConfig::default()
        };
        let (registry, event_workers) = FeedRegistry::start(db, config, ct.clone());

        registry
            .subscribe(SubscribeFeedCommand {
                crawl_policy: None,
                ..subscribe_command("runtime-default-crawl-policy", 3600)
            })
            .await?;

        let page = registry
            .list_subscriptions(SubscriptionsQuery {
                subscriber_id: subscriber_id(),
                after: None,
                first: 10,
            })
            .await?;

        assert_eq!(page.nodes.len(), 1);
        assert_eq!(page.nodes[0].crawl_policy, default_crawl_policy);

        ct.cancel();
        drop(event_workers);
        Ok(())
    }

    #[tokio::test]
    async fn runtime_subscribe_publishes_timeline_api_event_after_catchup() -> anyhow::Result<()> {
        let db = InMemoryFeedRegistryDb::new();
        let feed_url = feed_url("runtime-subscribe-api-event");
        {
            let mut state = db.state.lock().await;
            let id = EntryId::parse(format!("synd:entry:v1:{}", "a".repeat(64)))?;
            let entry = Entry::builder().id(id.clone()).build();
            state.feeds.entries.insert(
                id.clone(),
                StoredEntry {
                    feed_url: feed_url.clone(),
                    entry: SyndEntry::builder()
                        .order_key(entry.resolve_order_key(test_occurred_at()))
                        .entry(entry)
                        .build(),
                },
            );
            state.feeds.membership.insert(feed_url.clone(), vec![id]);
        }

        let ct = CancellationToken::new();
        let config = FeedRegistryConfig {
            workers: FeedRegistryWorkerConfig::with_poll_interval(Duration::from_millis(10)),
            ..FeedRegistryConfig::default()
        };
        let (registry, event_workers) = FeedRegistry::start(db, config, ct.clone());
        let mut api_events = registry.subscribe_events(subscriber_id());

        registry
            .create_timeline(CreateTimelineCommand {
                subscriber_id: subscriber_id(),
                name: "all".into(),
                filter_expression: "true".into(),
            })
            .await?;
        let output = registry
            .subscribe(SubscribeFeedCommand {
                feed_url: feed_url.clone(),
                ..subscribe_command("unused", 3600)
            })
            .await?;
        let SubscribeOutcome::Subscribed(subscription) = output.outcome else {
            anyhow::bail!("unexpected subscribe outcome: {:?}", output.outcome);
        };
        assert_eq!(subscription.feed_url, feed_url);

        let event = tokio::time::timeout(Duration::from_secs(1), api_events.recv()).await?;
        let event = event.map_err(|err| anyhow::anyhow!("api event recv failed: {err:?}"))?;
        let ApiEvent::TimelineChanged(event) = event;
        assert_eq!(event.subscriber_id, subscriber_id());
        assert_eq!(event.affected_feeds, vec![feed_url]);

        ct.cancel();
        drop(event_workers);
        Ok(())
    }

    #[tokio::test]
    async fn runtime_second_subscribe_returns_changed() -> anyhow::Result<()> {
        let db = InMemoryFeedRegistryDb::new();
        let ct = CancellationToken::new();
        let config = FeedRegistryConfig {
            workers: FeedRegistryWorkerConfig::with_poll_interval(Duration::from_millis(10)),
            ..FeedRegistryConfig::default()
        };
        let (registry, event_workers) = FeedRegistry::start(db, config, ct.clone());

        let first = registry
            .subscribe(subscribe_command("runtime-second-subscribe", 3600))
            .await?;
        let SubscribeOutcome::Subscribed(subscription) = first.outcome else {
            anyhow::bail!("unexpected first subscribe outcome: {:?}", first.outcome);
        };
        assert_eq!(subscription.feed_url, feed_url("runtime-second-subscribe"));

        let second = registry
            .subscribe(subscribe_command("runtime-second-subscribe", 600))
            .await?;
        let SubscribeOutcome::Changed(subscription) = second.outcome else {
            anyhow::bail!("unexpected second subscribe outcome: {:?}", second.outcome);
        };
        assert_eq!(subscription.subscriber_id, subscriber_id());
        assert_eq!(subscription.feed_url, feed_url("runtime-second-subscribe"));

        ct.cancel();
        drop(event_workers);
        Ok(())
    }
}
