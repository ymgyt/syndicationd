use serde::{Deserialize, Serialize};

/// Checks that source compiles in the timeline CEL environment.
pub trait CelCompiler {
    type Error;

    fn validate(&self, src: &CelSrc) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// A timeline membership rule. Deserialization trusts previously validated event data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    expression: CelSrc,
}

impl Filter {
    pub async fn compile<C: CelCompiler>(
        expression: CelSrc,
        compiler: &C,
    ) -> Result<Self, C::Error> {
        compiler.validate(&expression).await?;
        Ok(Self { expression })
    }

    /// The caller must ensure the expression has already been validated.
    pub fn new_unchecked(expression: CelSrc) -> Self {
        Self { expression }
    }

    pub fn match_all() -> Self {
        Self {
            expression: "true".into(),
        }
    }

    pub fn expression(&self) -> &CelSrc {
        &self.expression
    }
}

/// Original CEL source, which may be unvalidated.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CelSrc(String);

impl CelSrc {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for CelSrc {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl From<String> for CelSrc {
    fn from(text: String) -> Self {
        Self(text)
    }
}
