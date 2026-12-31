use super::{EntryWithPrevious, IdentifiedEntry};
use crate::{
    feed::pipeline::{Ctx, EntryBatch, Stage},
    journal::ProcessorResult,
};

pub(in crate::feed::pipeline) struct LoadStoredEntries;

impl Stage for LoadStoredEntries {
    type Input = EntryBatch<IdentifiedEntry>;
    type Output = EntryBatch<EntryWithPrevious>;

    async fn run(
        &self,
        batch: Self::Input,
        ctx: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Self::Output> {
        let ids: Vec<_> = batch.entries.iter().map(|entry| entry.id).collect();
        let mut stored = ctx.tx.find_entries(&ids).await?;
        let entries = batch
            .entries
            .into_iter()
            .map(|observed| EntryWithPrevious {
                previous: stored.remove(&observed.id),
                observed,
            })
            .collect();
        Ok(EntryBatch {
            source: batch.source,
            feed: batch.feed,
            entries,
        })
    }
}
