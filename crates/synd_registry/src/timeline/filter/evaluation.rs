use std::sync::Arc;

use cel::{Context, ExecutionError, SerializationError, Value, objects::ValueType};
use serde::Serialize;
use synd_feed::{
    entry::{Entry, EntryCategory},
    types::SubscriptionLabels,
};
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
    categories: &'a [EntryCategory],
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
    use synd_feed::entry::EntryId;

    #[tokio::test]
    async fn matches_publisher_categories_by_term() {
        let expression = FilterCompiler::default()
            .compile(&"entry.categories.exists(c, c.term == 'rust')".into())
            .await
            .unwrap();
        let feed = FilterContext {
            labels: SubscriptionLabels::default(),
        };
        let mut entry = Entry::builder()
            .id(EntryId::parse(format!("synd:entry:v1:{}", "a".repeat(64))).unwrap())
            .build();
        assert!(!expression.matches(&feed, &entry).unwrap());
        entry.set_categories([EntryCategory {
            term: "rust".into(),
            scheme: None,
            label: None,
        }]);
        assert!(expression.matches(&feed, &entry).unwrap());
    }
}
