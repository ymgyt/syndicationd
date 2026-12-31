use std::collections::BTreeSet;
use synd_domain::feed::entry::Category;

use super::IdentifiedEntry;
use crate::{
    feed::Feed,
    feed::pipeline::{Ctx, EntryStage},
    journal::ProcessorResult,
};

pub(in crate::feed::pipeline) struct SplitCategories {
    pub delimiter: char,
}

impl Default for SplitCategories {
    fn default() -> Self {
        Self { delimiter: ',' }
    }
}

impl EntryStage for SplitCategories {
    type Input = IdentifiedEntry;
    type Output = IdentifiedEntry;

    async fn run_entry(
        &self,
        mut entry: Self::Input,
        _: &Feed,
        _: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Option<Self::Output>> {
        let mut categories = BTreeSet::new();
        for category in &entry.inner.categories {
            for term in category.term().split(self.delimiter).map(str::trim) {
                if let Ok(category) = Category::new(
                    term.to_owned(),
                    category.scheme.clone(),
                    category.label.clone(),
                ) {
                    categories.insert(category);
                }
            }
        }
        entry.inner.categories = categories;
        Ok(Some(entry))
    }
}
