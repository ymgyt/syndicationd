use std::collections::BTreeSet;

use cel::{ExecutionError, SerializationError, Value, objects::ValueType};
use serde::Serialize;
use synd_domain::labels::Labels;
use synd_domain::{Entry, feed::entry::Category};
use thiserror::Error;

use super::TimelineSelection;

/// Feed variables available through the subscription.
#[derive(Clone, Debug, Serialize)]
pub struct FilterContext {
    pub labels: Labels,
}

impl TimelineSelection {
    pub(super) fn filter(
        &self,
        ctx: &FilterContext,
        entry: &Entry,
    ) -> Result<bool, EvaluationError> {
        let mut context = self.program.context();
        context.add_variable("feed", ctx)?;
        context.add_variable(
            "entry",
            EntryInput {
                categories: entry.categories(),
            },
        )?;
        match self.program.execute(&context)? {
            Value::Bool(matched) => Ok(matched),
            other => Err(EvaluationError::ExpectedBool(other.type_of())),
        }
    }
}

#[derive(Serialize)]
struct EntryInput<'a> {
    categories: &'a BTreeSet<Category>,
}

#[derive(Debug, Error)]
pub(super) enum EvaluationError {
    #[error("failed to bind timeline filter input: {0}")]
    InvalidInput(#[from] SerializationError),
    #[error(transparent)]
    Execution(#[from] ExecutionError),
    #[error("timeline filter returned {0}, expected bool")]
    ExpectedBool(ValueType),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cel::FilterCompiler,
        timeline::{Timeline, TimelineId},
    };
    use synd_domain::{
        EntryId, FeedId,
        feed::entry::{EntryContext, EntryInner, OrderTime},
        timeline::Filter,
    };

    #[tokio::test]
    async fn matches_publisher_categories_by_term() {
        let timeline = Timeline {
            id: TimelineId::generate(),
            name: "Rust".to_owned().into(),
            filter: Filter::new_unchecked("entry.categories.exists(c, c.term == 'rust')".into()),
            last_seq: 0,
        };
        let selection = TimelineSelection::prepare(&timeline, &FilterCompiler::default())
            .await
            .unwrap();
        let feed = FilterContext {
            labels: Labels::default(),
        };
        let mut inner = EntryInner {
            original_id: None,
            title: Some("Post".parse().unwrap()),
            published_at: None,
            updated_at: None,
            authors: vec![],
            links: vec![],
            summary: None,
            content: None,
            categories: BTreeSet::new(),
        };
        let feed_id = FeedId::generate();
        let ctx = EntryContext {
            feed_id,
            id: EntryId::generate(feed_id, &inner).unwrap(),
            order_time: OrderTime::resolve(&inner, jiff::Timestamp::UNIX_EPOCH),
        };
        assert!(
            !selection
                .filter(&feed, &Entry::new(ctx.clone(), inner.clone()))
                .unwrap()
        );
        inner
            .categories
            .insert(Category::new("rust".into(), None, None).unwrap());
        assert!(selection.filter(&feed, &Entry::new(ctx, inner)).unwrap());
    }
}
