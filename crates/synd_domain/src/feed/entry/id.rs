use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

/// An identifier supplied by the publisher, such as an Atom id or RSS guid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginalEntryId(String);

impl TryFrom<String> for OriginalEntryId {
    type Error = EmptyOriginalEntryId;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(EmptyOriginalEntryId);
        }
        if trimmed.len() == value.len() {
            return Ok(Self(value));
        }
        Ok(Self(trimmed.to_owned()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("original entry ID must contain non-whitespace text")]
pub struct EmptyOriginalEntryId;

impl OriginalEntryId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Identifies an article within its feed using a feed-specific SHA-256 digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId([u8; 32]);

impl EntryId {
    pub fn from_digest(digest: [u8; 32]) -> Self {
        Self(digest)
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in &self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl FromStr for EntryId {
    type Err = InvalidEntryId;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() != 64
            || !value
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(InvalidEntryId);
        }
        let mut digest = [0; 32];
        let (pairs, _) = value.as_bytes().as_chunks::<2>();
        for (byte, pair) in digest.iter_mut().zip(pairs) {
            let pair = str::from_utf8(pair).map_err(|_| InvalidEntryId)?;
            *byte = u8::from_str_radix(pair, 16).map_err(|_| InvalidEntryId)?;
        }
        Ok(Self::from_digest(digest))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("entry ID must contain exactly 64 lowercase hexadecimal digits")]
pub struct InvalidEntryId;

impl Serialize for EntryId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for EntryId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}
