use super::EntryWithPrevious;
use crate::{
    entry::EntryChange,
    feed::pipeline::{Ctx, EntryStage},
    feed::{Feed, FeedUpdateError},
    journal::ProcessorResult,
};

pub(in crate::feed::pipeline) struct DetermineEntryChange;

impl EntryStage for DetermineEntryChange {
    type Input = EntryWithPrevious;
    type Output = EntryChange;

    async fn run_entry(
        &self,
        input: EntryWithPrevious,
        feed: &Feed,
        _: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Option<EntryChange>> {
        if input
            .previous
            .as_ref()
            .is_some_and(|entry| entry.feed_id() != feed.id())
        {
            return Err(FeedUpdateError::FeedIdMismatch.into());
        }
        let change =
            EntryChange::determine(input.previous, input.observed.id, input.observed.inner)?;
        Ok(Some(change))
    }
}
