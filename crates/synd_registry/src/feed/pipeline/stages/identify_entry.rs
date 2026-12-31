use synd_feed::entry::{IdentifiedEntry, SourceEntry};

use crate::{
    event::ProcessorResult,
    feed::Feed,
    feed::pipeline::{Ctx, EntryStage},
};

pub(in crate::feed::pipeline) struct IdentifyEntry;

impl EntryStage for IdentifyEntry {
    type Input = SourceEntry;
    type Output = IdentifiedEntry;

    async fn run_entry(
        &self,
        input: SourceEntry,
        feed: &Feed,
        _: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Option<IdentifiedEntry>> {
        match IdentifiedEntry::identify(feed.url(), feed.feed_type(), input) {
            Ok(entry) => Ok(Some(entry)),
            Err(error) => {
                tracing::warn!(%error, feed_url = %feed.url(), "skip feed entry because EntryId cannot be generated");
                Ok(None)
            }
        }
    }
}
