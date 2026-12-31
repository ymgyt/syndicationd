//! Typed stages for projecting one accepted feed body.
mod stages;

use crate::{
    event::{Event, ProcessorResult},
    feed::{Feed, FeedSource},
    sqlite::Transaction,
};
use stages::{
    ApplyFeedUpdate, BuildFeedUpdate, DeduplicateEntries, DetermineEntryChange, IdentifyEntry,
    LoadStoredEntries, RemoveQueryParams, SplitCategories,
};
use std::collections::HashSet;
use synd_domain::feed::entry::EntryInner;
use synd_feed::entry::EntryId;

/// Per-run dependencies and decisions shared across stages.
pub(super) struct Ctx<'a, 'db> {
    tx: &'a mut Transaction<'db>,
    conflicting_ids: HashSet<EntryId>,
}

impl<'a, 'db> Ctx<'a, 'db> {
    pub fn new(tx: &'a mut Transaction<'db>) -> Self {
        Self {
            tx,
            conflicting_ids: HashSet::new(),
        }
    }

    fn skip_conflicting_entry(&mut self, id: &EntryId, source: &FeedSource) {
        if self.conflicting_ids.insert(id.clone()) {
            tracing::warn!(entry_id = %id, feed_url = %source.feed_url, "skipping conflicting declarations of one entry");
        }
    }
}

pub(super) trait Stage: Sync {
    type Input: Send;
    type Output: Send;

    fn run(
        &self,
        input: Self::Input,
        ctx: &mut Ctx<'_, '_>,
    ) -> impl Future<Output = ProcessorResult<Self::Output>> + Send;

    fn then<Next: Stage<Input = Self::Output>>(self, next: Next) -> Then<Self, Next>
    where
        Self: Sized,
    {
        Then(self, next)
    }

    fn when<T>(self, condition: fn(&Feed) -> bool) -> When<Self>
    where
        Self: Sized + Stage<Input = EntryBatch<T>, Output = EntryBatch<T>>,
    {
        When {
            stage: self,
            condition,
        }
    }
}

/// Evaluate the condition once per feed, before processing any entries.
pub(super) struct When<S> {
    stage: S,
    condition: fn(&Feed) -> bool,
}

impl<T: Send, S> Stage for When<S>
where
    S: Stage<Input = EntryBatch<T>, Output = EntryBatch<T>>,
{
    type Input = EntryBatch<T>;
    type Output = EntryBatch<T>;

    async fn run(
        &self,
        batch: Self::Input,
        ctx: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Self::Output> {
        if (self.condition)(&batch.feed) {
            self.stage.run(batch, ctx).await
        } else {
            Ok(batch)
        }
    }
}

pub(super) struct Then<A, B>(A, B);

impl<A: Stage, B: Stage<Input = A::Output>> Stage for Then<A, B> {
    type Input = A::Input;
    type Output = B::Output;

    async fn run(&self, input: A::Input, ctx: &mut Ctx<'_, '_>) -> ProcessorResult<B::Output> {
        let output = self.0.run(input, ctx).await?;
        self.1.run(output, ctx).await
    }
}

pub(super) struct EntryBatch<T> {
    pub source: FeedSource,
    pub feed: Feed,
    pub entries: Vec<T>,
}

/// A per-entry stage may skip an individual entry or fail the feed.
trait EntryStage: Sync {
    type Input: Send;
    type Output: Send;
    fn run_entry(
        &self,
        input: Self::Input,
        feed: &Feed,
        ctx: &mut Ctx<'_, '_>,
    ) -> impl Future<Output = ProcessorResult<Option<Self::Output>>> + Send;
}

struct ForEachEntry<S>(S);

impl<S: EntryStage> Stage for ForEachEntry<S> {
    type Input = EntryBatch<S::Input>;
    type Output = EntryBatch<S::Output>;

    async fn run(
        &self,
        batch: Self::Input,
        ctx: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Self::Output> {
        let mut entries = Vec::with_capacity(batch.entries.len());
        for input in batch.entries {
            if let Some(entry) = self.0.run_entry(input, &batch.feed, ctx).await? {
                entries.push(entry);
            }
        }
        Ok(EntryBatch {
            feed: batch.feed,
            source: batch.source,
            entries,
        })
    }
}

pub(super) fn default_pipeline() -> impl Stage<Input = EntryBatch<EntryInner>, Output = Vec<Event>>
{
    ForEachEntry(IdentifyEntry)
        .then(ForEachEntry(RemoveQueryParams::default()))
        .then(ForEachEntry(SplitCategories::default()).when(|feed| feed.feed_type().is_rss()))
        .then(DeduplicateEntries)
        .then(LoadStoredEntries)
        .then(ForEachEntry(DetermineEntryChange))
        .then(BuildFeedUpdate)
        .then(ApplyFeedUpdate)
}
