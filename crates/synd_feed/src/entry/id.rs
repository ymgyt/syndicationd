use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use thiserror::Error;

use crate::macros::impl_sqlx_encode_decode;

const PREFIX: &str = "synd:entry:v1:";
const DIGEST_HEX_LEN: usize = 64;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum EntryIdError {
    #[error("entry id must start with {PREFIX}")]
    InvalidPrefix,
    #[error("entry id digest must be {expected} hex chars, got {actual}")]
    InvalidDigestLength { expected: usize, actual: usize },
    #[error("entry id digest must be lowercase hex")]
    InvalidDigest,
}

/// Opaque identifier assigned by synd to a feed entry.
///
/// The string representation is `synd:entry:v1:<64 lowercase hex>`.
/// It is deterministic for the same feed URL and source entry fields, while
/// deliberately hiding raw feed fields such as id, URL, title, content, and summary.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EntryId(String);

impl EntryId {
    pub fn parse(value: impl Into<String>) -> Result<Self, EntryIdError> {
        let value = value.into();
        validate(&value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for EntryId {
    type Err = EntryIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl TryFrom<&str> for EntryId {
    type Error = EntryIdError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for EntryId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for EntryId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(de::Error::custom)
    }
}

impl_sqlx_encode_decode!(EntryId as String);

fn validate(value: &str) -> Result<(), EntryIdError> {
    let Some(digest) = value.strip_prefix(PREFIX) else {
        return Err(EntryIdError::InvalidPrefix);
    };
    if digest.len() != DIGEST_HEX_LEN {
        return Err(EntryIdError::InvalidDigestLength {
            expected: DIGEST_HEX_LEN,
            actual: digest.len(),
        });
    }
    if !digest
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(EntryIdError::InvalidDigest);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_canonical_entry_id() {
        let id = EntryId::parse(format!("{}{}", PREFIX, "a".repeat(DIGEST_HEX_LEN))).unwrap();

        assert_eq!(
            id.as_str(),
            format!("{}{}", PREFIX, "a".repeat(DIGEST_HEX_LEN))
        );
    }

    #[test]
    fn parse_rejects_invalid_entry_id() {
        assert_eq!(
            EntryId::parse("raw-feed-id"),
            Err(EntryIdError::InvalidPrefix)
        );
        assert_eq!(
            EntryId::parse(format!("{PREFIX}abc")),
            Err(EntryIdError::InvalidDigestLength {
                expected: DIGEST_HEX_LEN,
                actual: 3,
            })
        );
        assert_eq!(
            EntryId::parse(format!("{}{}", PREFIX, "A".repeat(DIGEST_HEX_LEN))),
            Err(EntryIdError::InvalidDigest)
        );
    }
}
