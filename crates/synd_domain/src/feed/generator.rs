use serde::{Deserialize, Serialize};

/// Software that generated the feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Generator {
    pub content: String,
    pub uri: Option<String>,
    pub version: Option<String>,
}
