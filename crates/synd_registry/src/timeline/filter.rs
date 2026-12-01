use std::sync::{Arc, LazyLock};

use cel::{Env, ParseErrors, Program};
use moka::future::Cache;
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod evaluation;

pub use evaluation::{EvaluationError, FilterContext};

/// The original CEL source text of a timeline filter expression.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[cfg_attr(feature = "graphql", derive(async_graphql::NewType))]
#[cfg_attr(not(feature = "graphql"), derive(derive_more::From))]
#[serde(transparent)]
#[sqlx(transparent)]
pub struct CelText(String);

impl CelText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for CelText {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

/// A timeline membership expression compiled in its CEL environment.
pub struct FilterExpression {
    cel_text: CelText,
    env: Arc<Env>,
    program: Program,
}

impl FilterExpression {
    pub fn cel_text(&self) -> &CelText {
        &self.cel_text
    }
}

/// The stored membership rule of a timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Filter {
    #[sqlx(rename = "filter_expression")]
    pub expression: CelText,
}

impl From<&FilterExpression> for Filter {
    fn from(expression: &FilterExpression) -> Self {
        Self {
            expression: expression.cel_text().clone(),
        }
    }
}

impl Filter {
    pub(crate) fn match_all() -> Self {
        Self {
            expression: "true".into(),
        }
    }
}

#[derive(Debug, Error)]
#[error("invalid timeline filter expression: {0}")]
pub struct FilterCompileError(#[source] Arc<ParseErrors>);

/// Compiles and reuses programs within the same CEL environment.
#[derive(Clone)]
pub struct FilterCompiler {
    env: Arc<Env>,
    expressions: Cache<CelText, Arc<FilterExpression>>,
}

impl Default for FilterCompiler {
    fn default() -> Self {
        Self {
            env: Arc::new(Env::stdlib().with_optional_support(true)),
            expressions: Cache::new(1024),
        }
    }
}

impl FilterCompiler {
    pub(crate) fn shared() -> &'static Self {
        static COMPILER: LazyLock<FilterCompiler> = LazyLock::new(FilterCompiler::default);
        &COMPILER
    }

    pub async fn compile(
        &self,
        cel_text: &CelText,
    ) -> Result<Arc<FilterExpression>, FilterCompileError> {
        self.expressions
            .try_get_with_by_ref(cel_text, async {
                let program = self.env.compile(cel_text.as_str())?;
                Ok(Arc::new(FilterExpression {
                    cel_text: cel_text.clone(),
                    env: Arc::clone(&self.env),
                    program,
                }))
            })
            .await
            .map_err(FilterCompileError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn compilation_preserves_the_original_cel_text() -> Result<(), FilterCompileError> {
        let compiler = FilterCompiler::default();
        let source = "  'topic' in feed.labels && feed.labels.topic == 'rust'  ";
        let expression = compiler.compile(&source.into()).await?;

        assert_eq!(expression.cel_text().as_str(), source);
        assert!(compiler.compile(&"(".into()).await.is_err());
        Ok(())
    }
}
