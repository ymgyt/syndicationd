use std::str::FromStr;

use thiserror::Error;

/// A nonempty title trimmed of surrounding whitespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title(String);

impl Title {
    pub fn as_str(&self) -> &str {
        &self.0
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
