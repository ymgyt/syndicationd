use serde::{Deserialize, Serialize};

/// The rule that determines which entries belong to a timeline.
// Deserialization trusts expressions already validated by the registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct TimelineFilter {
    expression: CelSrc,
}

impl TimelineFilter {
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

/// Source text of a Common Expression Language (CEL) expression.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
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
