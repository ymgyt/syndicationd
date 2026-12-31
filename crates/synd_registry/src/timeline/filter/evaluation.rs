use std::{collections::BTreeSet, sync::Arc};

use cel::{Context, ExecutionError, SerializationError, Value, objects::ValueType};
use serde::Serialize;
use synd_domain::{Entry, feed::entry::Category};
use synd_feed::types::SubscriptionLabels;
use thiserror::Error;

use super::FilterExpression;

/// Feed variables available through the subscription.
#[derive(Clone, Debug, Serialize)]
pub struct FilterContext {
    pub labels: SubscriptionLabels,
}

impl FilterExpression {
    pub fn matches(&self, feed: &FilterContext, entry: &Entry) -> Result<bool, EvaluationError> {
        let mut context = Context::with_env(Arc::clone(&self.env));
        context.add_variable("feed", feed)?;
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
pub enum EvaluationError {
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
    use crate::timeline::FilterCompiler;
    use synd_domain::{
        EntryId, FeedId,
        feed::entry::{EntryContext, EntryInner, OrderTime},
    };

    #[tokio::test]
    async fn matches_publisher_categories_by_term() {
        let expression = FilterCompiler::default()
            .compile(&"entry.categories.exists(c, c.term == 'rust')".into())
            .await
            .unwrap();
        let feed = FilterContext {
            labels: SubscriptionLabels::default(),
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
            !expression
                .matches(&feed, &Entry::new(ctx.clone(), inner.clone()))
                .unwrap()
        );
        inner
            .categories
            .insert(Category::new("rust".into(), None, None).unwrap());
        assert!(expression.matches(&feed, &Entry::new(ctx, inner)).unwrap());
    }
}
