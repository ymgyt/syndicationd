pub(crate) mod document;
pub(crate) mod model;

use std::{collections::HashMap, future::Future};

use chrono::{DateTime, Utc};
use synd_feed::{
    entry::EntryId,
    types::{Feed, FeedUrl},
};

use crate::{
    crawl::{
        blob::{BlobRef, PutBlobCommand},
        due::CrawlDueInput,
        state::{CrawlState, UpsertCrawlStateCommand},
        target_list::{CrawlTarget, FeedSubscriptions},
    },
    entry::{Entries, SubscribedEntry},
    error::{FeedRegistryError, RegistryDbError, RegistryDbResult},
    event::{EventJournal, EventJournalAppend, TimelineCreatedEvent},
    feed::FeedUpdate,
    query::{
        Subscriptions, SubscriptionsQuery, TimelineChangesPage, TimelineChangesQuery,
        TimelineEntriesPage, TimelineEntriesQuery, TimelinesQuery,
    },
    subscription::{FeedSubscriptionAttrs, SubscriberId, SubscriptionKey},
    timeline::{
        EntryMemberships, FilterContexts, MembershipChange, SelectionEntries, SubscriberTimeline,
        Timeline, TimelineId,
    },
};

/// Opens registry database transactions.
pub trait FeedRegistryDb: Clone + Send + Sync + 'static {
    type Tx<'a>: EventJournal + EventJournalAppend + CommitTx + Send
    where
        Self: 'a;

    fn begin(&self) -> impl Future<Output = Result<Self::Tx<'_>, RegistryDbError>> + Send;

    /// Returns an entry from one of the subscriber's feeds.
    fn get_entry(
        &self,
        subscriber_id: &SubscriberId,
        entry_id: &EntryId,
    ) -> impl Future<Output = RegistryDbResult<Option<SubscribedEntry>>> + Send;

    /// Lists committed subscriptions in URL order.
    async fn list_subscriptions(&self, query: SubscriptionsQuery) -> RegistryDbResult<Subscriptions>
    where
        for<'tx> Self::Tx<'tx>: SubscriptionDb,
    {
        let mut tx = self.begin().await?;
        let page = tx.list_subscriptions(query).await?;
        tx.commit().await?;
        Ok(page)
    }

    /// Lists committed timelines in name order for one subscriber.
    async fn list_timelines(&self, query: TimelinesQuery) -> RegistryDbResult<Vec<Timeline>>
    where
        for<'tx> Self::Tx<'tx>: TimelineDb,
    {
        self.with_tx(async |tx| tx.list_timelines(query).await)
            .await
    }
}

/// Runs a fallible operation in a transaction and returns its value after commit.
pub trait FeedRegistryDbExt: FeedRegistryDb {
    async fn with_tx<T, E>(
        &self,
        operation: impl for<'db> AsyncFnOnce(&mut Self::Tx<'db>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<RegistryDbError>,
    {
        let mut tx = self.begin().await?;
        let output = operation(&mut tx).await?;
        tx.commit().await?;
        Ok(output)
    }
}

impl<D: FeedRegistryDb> FeedRegistryDbExt for D {}

/// Transactional operations over feed subscription state.
pub trait SubscriptionDb {
    /// Creates or updates the relation. `now` becomes `subscribed_at` on
    /// creation; editing an existing relation keeps the original value.
    fn upsert_subscription(
        &mut self,
        subscription: &SubscriptionKey,
        attrs: FeedSubscriptionAttrs,
        now: DateTime<Utc>,
    ) -> impl Future<Output = RegistryDbResult<()>> + Send;

    fn delete_subscription(
        &mut self,
        subscriber_id: &SubscriberId,
        feed_url: &FeedUrl,
    ) -> impl Future<Output = RegistryDbResult<()>> + Send;

    fn has_subscription(
        &mut self,
        subscriber_id: &SubscriberId,
        feed_url: &FeedUrl,
    ) -> impl Future<Output = RegistryDbResult<bool>> + Send;

    fn list_subscriptions(
        &mut self,
        query: SubscriptionsQuery,
    ) -> impl Future<Output = RegistryDbResult<Subscriptions>> + Send;

    fn load_feed_subscriptions(
        &mut self,
        feed_url: &FeedUrl,
    ) -> impl Future<Output = RegistryDbResult<FeedSubscriptions>> + Send;
}

/// Transactional operations over crawl target state.
pub trait CrawlTargetDb {
    /// Writes the target's declared state. A pending manual request on the
    /// row is preserved: it belongs to the request/completion lifecycle.
    fn upsert_target(
        &mut self,
        target: &CrawlTarget,
    ) -> impl Future<Output = RegistryDbResult<()>> + Send;

    fn load_target(
        &mut self,
        feed_url: &FeedUrl,
    ) -> impl Future<Output = RegistryDbResult<Option<CrawlTarget>>> + Send;

    /// Loads the scheduler facts for one active target.
    fn load_crawl_due_input(
        &mut self,
        feed_url: &FeedUrl,
    ) -> impl Future<Output = RegistryDbResult<Option<CrawlDueInput>>> + Send;

    /// Loads the scheduler facts for every active target.
    fn list_crawl_due_inputs(
        &mut self,
    ) -> impl Future<Output = RegistryDbResult<Vec<CrawlDueInput>>> + Send;

    /// Marks a pending manual crawl request unless one is already pending.
    fn set_manual_request(
        &mut self,
        feed_url: &FeedUrl,
        requested_at: DateTime<Utc>,
    ) -> impl Future<Output = RegistryDbResult<()>> + Send;

    /// Clears a pending manual request served by a crawl that started at or
    /// after it. Requests made while the crawl was running stay pending.
    fn clear_manual_request(
        &mut self,
        feed_url: &FeedUrl,
        served_by_crawl_started_at: DateTime<Utc>,
    ) -> impl Future<Output = RegistryDbResult<()>> + Send;
}

/// Transactional operations over per-feed crawl observation state.
pub trait CrawlStateDb {
    fn load_crawl_state(
        &mut self,
        feed_url: &FeedUrl,
    ) -> impl Future<Output = RegistryDbResult<Option<CrawlState>>> + Send;

    fn upsert_crawl_state(
        &mut self,
        command: UpsertCrawlStateCommand,
    ) -> impl Future<Output = RegistryDbResult<()>> + Send;
}

/// Transactional generic blob-store operations.
pub trait BlobDb {
    fn put_blob(
        &mut self,
        command: PutBlobCommand,
    ) -> impl Future<Output = RegistryDbResult<BlobRef>> + Send;

    fn load_blob(
        &mut self,
        blob: BlobRef,
    ) -> impl Future<Output = RegistryDbResult<Vec<u8>>> + Send;
}

/// Transactional operations over parsed current feed state.
pub trait FeedDb {
    fn load_entries(
        &mut self,
        entry_ids: &[EntryId],
    ) -> impl Future<Output = RegistryDbResult<Entries>> + Send;

    fn apply_feed_update(
        &mut self,
        update: &FeedUpdate,
    ) -> impl Future<Output = RegistryDbResult<()>> + Send;

    fn load_feeds(
        &mut self,
        feed_urls: &[FeedUrl],
    ) -> impl Future<Output = RegistryDbResult<HashMap<FeedUrl, Feed>>> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertTimelineOutcome {
    Inserted,
    /// This subscriber already has a timeline with the requested name.
    NameAlreadyExists,
}

/// Transactional operations for reading and applying timeline membership.
pub trait TimelineDb {
    fn load_timeline(
        &mut self,
        subscriber_id: &SubscriberId,
        timeline_id: TimelineId,
    ) -> impl Future<Output = RegistryDbResult<Option<Timeline>>> + Send;

    /// Saves the current definition of a subscriber's existing timeline.
    fn save_timeline(
        &mut self,
        subscriber_id: &SubscriberId,
        timeline: &Timeline,
    ) -> impl Future<Output = Result<(), FeedRegistryError>> + Send;

    fn list_timelines(
        &mut self,
        query: TimelinesQuery,
    ) -> impl Future<Output = RegistryDbResult<Vec<Timeline>>> + Send;

    fn insert_timeline(
        &mut self,
        timeline: &TimelineCreatedEvent,
    ) -> impl Future<Output = RegistryDbResult<InsertTimelineOutcome>> + Send;

    /// Catalog entries from the subscriber's feeds, ordered by feed URL and entry ID.
    fn subscribed_entry_ids(
        &mut self,
        subscriber_id: &SubscriberId,
    ) -> impl Future<Output = RegistryDbResult<Vec<(FeedUrl, EntryId)>>> + Send;

    /// Entries in the feed's latest snapshot, ordered by entry ID.
    fn snapshot_entry_ids(
        &mut self,
        feed_url: &FeedUrl,
    ) -> impl Future<Output = RegistryDbResult<Vec<EntryId>>> + Send;

    fn list_timeline_entries(
        &mut self,
        query: TimelineEntriesQuery,
    ) -> impl Future<Output = RegistryDbResult<TimelineEntriesPage>> + Send;

    fn list_timeline_changes(
        &mut self,
        query: TimelineChangesQuery,
    ) -> impl Future<Output = RegistryDbResult<TimelineChangesPage>> + Send;

    fn all_timelines(
        &mut self,
    ) -> impl Future<Output = RegistryDbResult<Vec<SubscriberTimeline>>> + Send;

    fn load_filter_contexts(
        &mut self,
        feed_urls: &[FeedUrl],
    ) -> impl Future<Output = RegistryDbResult<FilterContexts>> + Send;

    fn load_selection_entries(
        &mut self,
        entry_ids: &[EntryId],
    ) -> impl Future<Output = RegistryDbResult<SelectionEntries>> + Send;

    fn load_entry_memberships(
        &mut self,
        entry_ids: &[EntryId],
    ) -> impl Future<Output = RegistryDbResult<EntryMemberships>> + Send;

    fn apply_membership_changes(
        &mut self,
        entry_id: &EntryId,
        changes: &[MembershipChange],
    ) -> impl Future<Output = RegistryDbResult<()>> + Send;

    fn apply_feed_unsubscribed(
        &mut self,
        subscription: &SubscriptionKey,
    ) -> impl Future<Output = RegistryDbResult<Option<SubscriberId>>> + Send;
}

/// Commits a registry database transaction.
pub trait CommitTx {
    fn commit(self) -> impl Future<Output = RegistryDbResult<()>> + Send;
}
