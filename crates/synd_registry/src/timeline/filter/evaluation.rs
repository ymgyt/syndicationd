use std::sync::Arc;

use cel::{Context, Env, ExecutionError, Program, SerializationError, Value, objects::ValueType};
use serde::Serialize;
use synd_feed::{
    entry::{Entry, LabelDecodeError, SourceCategory},
    types::SubscriptionLabels,
};
use thiserror::Error;

/// Feed variables visible to a timeline owner through their subscription.
#[derive(Clone, Debug, Serialize)]
pub struct FilterContext {
    pub labels: SubscriptionLabels,
}

/// A timeline filter ready to evaluate in the environment that compiled it.
#[derive(Clone)]
pub struct CompiledFilter {
    env: Arc<Env>,
    program: Arc<Program>,
}

impl CompiledFilter {
    pub(super) fn new(env: Arc<Env>, program: Program) -> Self {
        Self {
            env,
            program: Arc::new(program),
        }
    }

    pub fn matches(&self, feed: &FilterContext, entry: &Entry) -> Result<bool, EvaluationError> {
        let mut context = Context::with_env(Arc::clone(&self.env));
        context.add_variable("feed", feed)?;
        context.add_variable("entry", EntryInput::try_from(entry)?)?;
        match self.program.execute(&context)? {
            Value::Bool(matched) => Ok(matched),
            other => Err(EvaluationError::ExpectedBool(other.type_of())),
        }
    }
}

#[derive(Serialize)]
struct EntryInput {
    category: Vec<SourceCategory>,
}

impl TryFrom<&Entry> for EntryInput {
    type Error = LabelDecodeError;

    fn try_from(entry: &Entry) -> Result<Self, Self::Error> {
        Ok(Self {
            category: entry.source_categories()?.unwrap_or_default(),
        })
    }
}

#[derive(Debug, Error)]
pub enum EvaluationError {
    #[error(transparent)]
    InvalidCategory(#[from] LabelDecodeError),
    #[error("failed to bind timeline filter input: {0}")]
    InvalidInput(#[from] SerializationError),
    #[error(transparent)]
    Execution(#[from] ExecutionError),
    #[error("timeline filter returned {0}, expected bool")]
    ExpectedBool(ValueType),
}
