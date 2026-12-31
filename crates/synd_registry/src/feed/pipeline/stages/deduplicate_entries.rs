use std::collections::{HashMap, hash_map::Entry as MapEntry};

use super::IdentifiedEntry;
use crate::{
    feed::pipeline::{Ctx, EntryBatch, Stage},
    journal::ProcessorResult,
};

pub(in crate::feed::pipeline) struct DeduplicateEntries;

impl Stage for DeduplicateEntries {
    type Input = EntryBatch<IdentifiedEntry>;
    type Output = EntryBatch<IdentifiedEntry>;

    async fn run(
        &self,
        mut batch: Self::Input,
        ctx: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Self::Output> {
        let mut first_index = HashMap::new();
        let mut unique = Vec::with_capacity(batch.entries.len());
        for entry in batch.entries {
            match first_index.entry(entry.id) {
                MapEntry::Vacant(slot) => {
                    slot.insert(unique.len());
                    unique.push(entry);
                }
                MapEntry::Occupied(slot) if unique[*slot.get()].inner != entry.inner => {
                    ctx.skip_conflicting_entry(entry.id, &batch.source);
                }
                MapEntry::Occupied(_) => {}
            }
        }
        unique.retain(|entry| !ctx.conflicting_ids.contains(&entry.id));
        batch.entries = unique;
        Ok(batch)
    }
}
