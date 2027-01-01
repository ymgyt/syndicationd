use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use thiserror::Error;

use super::{EntryInner, FeedId, Title};

/// An identifier supplied by the publisher, such as an Atom id or RSS guid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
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
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "jsonschema", schemars(extend("pattern" = "^[0-9a-f]{64}$")))]
pub struct EntryId(#[cfg_attr(feature = "jsonschema", schemars(with = "String"))] [u8; 32]);

impl EntryId {
    /// Prefer the publisher's ID, then the article URL, title, content and summary.
    pub fn generate(feed_id: FeedId, inner: &EntryInner) -> Result<Self, EntryIdError> {
        let value = inner
            .original_id
            .as_ref()
            .map(OriginalEntryId::as_str)
            .or_else(|| inner.website_url())
            .or_else(|| inner.title.as_ref().map(Title::as_str))
            .or_else(|| {
                [&inner.body.content, &inner.body.summary]
                    .into_iter()
                    .flatten()
                    .filter_map(|content| content.body.as_deref())
                    .map(str::trim)
                    .find(|text| !text.is_empty())
            })
            .ok_or(EntryIdError)?;

        let digest = Sha256::new()
            .chain_update(feed_id.as_uuid().as_bytes())
            .chain_update(value.as_bytes())
            .finalize();
        Ok(Self::from_digest(digest.into()))
    }

    pub fn from_digest(digest: [u8; 32]) -> Self {
        Self(digest)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("entry has no original ID, article URL, title, content or summary")]
pub struct EntryIdError;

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

#[cfg(test)]
mod tests {
    use super::{EntryId, EntryInner, FeedId, OriginalEntryId};
    use crate::_test::{alternate_link, empty_entry};

    #[test]
    fn respect_original_id() {
        let feed_id = FeedId::generate();
        let mut entry = EntryInner {
            original_id: Some(OriginalEntryId::try_from("abc".to_owned()).unwrap()),
            title: Some("Rust guide".parse().unwrap()),
            links: vec![alternate_link("https://example.org/old")],
            ..empty_entry()
        };
        let id = EntryId::generate(feed_id, &entry).unwrap();

        entry.links = vec![alternate_link("https://example.org/new")];
        entry.title = Some("Revised Rust guide".parse().unwrap());

        assert_eq!(EntryId::generate(feed_id, &entry).unwrap(), id);

        entry.original_id = Some(OriginalEntryId::try_from("def".to_owned()).unwrap());
        assert_ne!(EntryId::generate(feed_id, &entry).unwrap(), id);
    }
}
