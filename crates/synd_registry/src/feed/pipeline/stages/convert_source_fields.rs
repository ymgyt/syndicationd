use synd_feed::{
    entry::{Entry, IdentifiedEntry},
    types::FeedMeta,
};

use crate::{
    event::ProcessorResult,
    feed::pipeline::{Ctx, EntryStage},
};

pub(in crate::feed::pipeline) struct ConvertSourceFields;

impl EntryStage for ConvertSourceFields {
    type Input = IdentifiedEntry;
    type Output = Entry;

    async fn run_entry(
        &self,
        input: IdentifiedEntry,
        _: &FeedMeta,
        _: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Option<Entry>> {
        Ok(Some(input.into_entry()))
    }
}
