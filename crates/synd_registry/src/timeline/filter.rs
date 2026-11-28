use std::sync::Arc;

use cel::{Env, ParseErrors};
use moka::future::Cache;
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod evaluation;

pub use evaluation::{CompiledFilter, EvaluationError, FilterContext};

/// CEL source as supplied by the timeline owner.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(transparent)]
#[sqlx(transparent)]
pub struct FilterExpression(String);

impl FilterExpression {
    pub fn new(source: impl Into<String>) -> Self {
        Self(source.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for FilterExpression {
    fn default() -> Self {
        Self::new("true")
    }
}

/// The stored membership rule of a timeline.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Filter {
    #[sqlx(rename = "filter_expression")]
    pub expression: FilterExpression,
}

impl Filter {
    pub(super) async fn from_expression(
        expression: FilterExpression,
        compiler: &FilterCompiler,
    ) -> Result<Self, FilterCompileError> {
        compiler.compile(&expression).await?;
        Ok(Self { expression })
    }
}

#[derive(Debug, Error)]
#[error("invalid timeline filter expression: {0}")]
pub struct FilterCompileError(#[source] Arc<ParseErrors>);

/// Compiles and reuses programs within the same CEL environment.
#[derive(Clone)]
pub struct FilterCompiler {
    env: Arc<Env>,
    programs: Cache<FilterExpression, CompiledFilter>,
}

impl Default for FilterCompiler {
    fn default() -> Self {
        Self {
            env: Arc::new(Env::stdlib().with_optional_support(true)),
            programs: Cache::new(1024),
        }
    }
}

impl FilterCompiler {
    pub async fn compile(
        &self,
        expression: &FilterExpression,
    ) -> Result<CompiledFilter, FilterCompileError> {
        self.programs
            .try_get_with_by_ref(expression, async {
                let program = self.env.compile(expression.as_str())?;
                Ok(CompiledFilter::new(Arc::clone(&self.env), program))
            })
            .await
            .map_err(FilterCompileError)
    }
}
