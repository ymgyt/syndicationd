use synd_domain::feed::FeedType;
use synd_feed::entry::{Entry, EntryCategory};

use crate::{
    event::ProcessorResult,
    feed::pipeline::{Ctx, EntryBatch, Stage},
};

pub(in crate::feed::pipeline) struct SplitRssCategories {
    pub rss_delimiter: char,
}

impl Default for SplitRssCategories {
    fn default() -> Self {
        Self { rss_delimiter: ',' }
    }
}

impl Stage for SplitRssCategories {
    type Input = EntryBatch<Entry>;
    type Output = EntryBatch<Entry>;

    async fn run(
        &self,
        mut batch: Self::Input,
        _: &mut Ctx<'_, '_>,
    ) -> ProcessorResult<Self::Output> {
        if !matches!(
            batch.feed.feed_type(),
            FeedType::Rss0 | FeedType::Rss1 | FeedType::Rss2
        ) {
            return Ok(batch);
        }

        for entry in &mut batch.entries {
            let mut terms = Vec::new();
            for category in entry.categories() {
                for term in category.term.split(self.rss_delimiter).map(str::trim) {
                    terms.push(EntryCategory {
                        term: term.to_owned(),
                        scheme: category.scheme.clone(),
                        label: category.label.clone(),
                    });
                }
            }
            entry.set_categories(terms);
        }
        Ok(batch)
    }
}
