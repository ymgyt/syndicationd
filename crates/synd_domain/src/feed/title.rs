use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A nonempty title trimmed of surrounding whitespace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Title(String);

impl Title {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Title {
    type Error = EmptyTitle;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl FromStr for Title {
    type Err = EmptyTitle;

    /// Accepts plain text after the feed parser has handled any markup.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        if text.is_empty() {
            return Err(EmptyTitle);
        }
        Ok(Self(text.to_owned()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("title must contain non-whitespace text")]
pub struct EmptyTitle;
