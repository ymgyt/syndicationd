use synd_feed::entry::{Entry, IdentifiedEntry};

use crate::{
    event::ProcessorResult,
    feed::Feed,
    feed::pipeline::{Ctx, EntryStage},
};

pub(in crate::feed::pipeline) struct ConvertSourceFields;

impl EntryStage for ConvertSourceFields {
    type Input = IdentifiedEntry;
    type Output = Entry;

    async fn run_entry(
        &self,
        input: IdentifiedEntry,
        _: &Feed,
        _: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Option<Entry>> {
        Ok(Some(input.into_entry()))
    }
}
