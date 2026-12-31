use std::sync::Arc;

use cel::{Context, Env, ExecutionError, ParseErrors, Program, Value};
use moka::future::Cache;
use synd_domain::timeline::{CelCompiler, CelSrc};
use thiserror::Error;

/// A compiled CEL program and its execution environment.
pub struct CelProgram {
    env: Arc<Env>,
    program: Program,
}

impl CelProgram {
    pub(crate) fn context(&self) -> Context<'static, 'static> {
        Context::with_env(Arc::clone(&self.env))
    }

    pub(crate) fn execute(&self, context: &Context) -> Result<Value, ExecutionError> {
        self.program.execute(context)
    }
}

#[derive(Debug, Error)]
#[error("invalid timeline filter expression: {0}")]
pub struct FilterCompileError(#[source] Arc<ParseErrors>);

/// Compiles and reuses programs within the same CEL environment.
#[derive(Clone)]
pub struct FilterCompiler {
    env: Arc<Env>,
    programs: Cache<CelSrc, Arc<CelProgram>>,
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
    pub async fn compile(&self, src: &CelSrc) -> Result<Arc<CelProgram>, FilterCompileError> {
        self.programs
            .try_get_with_by_ref(src, async {
                let program = self.env.compile(src.as_str())?;
                Ok(Arc::new(CelProgram {
                    env: Arc::clone(&self.env),
                    program,
                }))
            })
            .await
            .map_err(FilterCompileError)
    }
}

impl CelCompiler for FilterCompiler {
    type Error = FilterCompileError;

    async fn validate(&self, src: &CelSrc) -> Result<(), Self::Error> {
        self.compile(src).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use synd_domain::timeline::Filter;

    use super::*;

    #[tokio::test]
    async fn compilation_preserves_the_original_src() -> Result<(), FilterCompileError> {
        let compiler = FilterCompiler::default();
        let source = "  'topic' in feed.labels && feed.labels.topic == 'rust'  ";
        let filter = Filter::compile(source.into(), &compiler).await?;

        assert_eq!(filter.expression().as_str(), source);
        assert!(Filter::compile("(".into(), &compiler).await.is_err());
        Ok(())
    }
}
