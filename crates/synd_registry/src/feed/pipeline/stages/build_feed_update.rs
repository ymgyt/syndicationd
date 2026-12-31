use crate::{
    entry::EntryChange,
    feed::FeedUpdate,
    feed::pipeline::{Ctx, EntryBatch, Stage},
    journal::ProcessorResult,
};

pub(in crate::feed::pipeline) struct BuildFeedUpdate;

impl Stage for BuildFeedUpdate {
    type Input = EntryBatch<EntryChange>;
    type Output = FeedUpdate;

    async fn run(&self, batch: Self::Input, ctx: &mut Ctx<'_, '_>) -> ProcessorResult<FeedUpdate> {
        let membership = batch.entries.iter().map(EntryChange::entry_id).collect();
        let changes = batch
            .entries
            .into_iter()
            .filter_map(|change| change.into_write(batch.feed.id(), batch.source.seen_at))
            .collect();
        let (feed_id, inner) = batch.feed.into_parts();
        Ok(FeedUpdate {
            source: batch.source,
            feed_id,
            inner,
            membership,
            preserve_membership: std::mem::take(&mut ctx.conflicting_ids),
            entry_changes: changes,
        })
    }
}
