//! Typed stages for projecting one accepted feed body.
mod stages;

use crate::{
    event::{Event, ProcessorResult},
    feed::{Feed, FeedSource},
    sqlite::db2,
};
use stages::{
    ApplyFeedUpdate, BuildFeedUpdate, ConvertSourceFields, DeduplicateEntries,
    DetermineEntryChange, IdentifyEntry, LoadStoredEntries, RemoveQueryParams, SplitRssCategories,
};
use std::collections::HashSet;
use synd_feed::{
    entry::{EntryId, SourceEntry},
    types::FeedMeta,
};

/// Per-run dependencies and decisions shared across stages.
pub(super) struct Ctx<'a, 'db> {
    tx: &'a mut db2::Transaction<'db>,
    conflicting_ids: HashSet<EntryId>,
}

impl<'a, 'db> Ctx<'a, 'db> {
    pub fn new(tx: &'a mut db2::Transaction<'db>) -> Self {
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
        meta: &FeedMeta,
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
            if let Some(entry) = self.0.run_entry(input, &batch.feed.meta, ctx).await? {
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

pub(super) fn default_pipeline() -> impl Stage<Input = EntryBatch<SourceEntry>, Output = Vec<Event>>
{
    ForEachEntry(IdentifyEntry)
        .then(ForEachEntry(ConvertSourceFields))
        .then(ForEachEntry(RemoveQueryParams::default()))
        .then(SplitRssCategories::default())
        .then(DeduplicateEntries)
        .then(LoadStoredEntries)
        .then(ForEachEntry(DetermineEntryChange))
        .then(BuildFeedUpdate)
        .then(ApplyFeedUpdate)
}
