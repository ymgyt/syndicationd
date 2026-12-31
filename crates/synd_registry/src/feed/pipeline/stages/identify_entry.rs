use synd_domain::feed::entry::{EntryId, EntryInner};

use super::IdentifiedEntry;
use crate::{
    feed::Feed,
    feed::pipeline::{Ctx, EntryStage},
    journal::ProcessorResult,
};

pub(in crate::feed::pipeline) struct IdentifyEntry;

impl EntryStage for IdentifyEntry {
    type Input = EntryInner;
    type Output = IdentifiedEntry;

    async fn run_entry(
        &self,
        inner: EntryInner,
        feed: &Feed,
        _: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Option<IdentifiedEntry>> {
        match EntryId::generate(feed.id(), &inner) {
            Ok(id) => Ok(Some(IdentifiedEntry { id, inner })),
            Err(error) => {
                tracing::warn!(%error, feed_url = %feed.url(), "skip feed entry because EntryId cannot be generated");
                Ok(None)
            }
        }
    }
}
