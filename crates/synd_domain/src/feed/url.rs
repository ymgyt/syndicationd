use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

pub(super) fn is_http(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

/// The HTTP or HTTPS endpoint from which a feed is fetched.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "Url")]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct FeedUrl(Url);

impl FeedUrl {
    pub fn parse(input: &str) -> Result<Self, FeedUrlError> {
        Url::parse(input)?.try_into()
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl TryFrom<Url> for FeedUrl {
    type Error = FeedUrlError;

    fn try_from(url: Url) -> Result<Self, Self::Error> {
        is_http(&url)
            .then_some(Self(url))
            .ok_or(FeedUrlError::UnsupportedScheme)
    }
}

impl From<FeedUrl> for Url {
    fn from(url: FeedUrl) -> Self {
        url.0
    }
}

impl FromStr for FeedUrl {
    type Err = FeedUrlError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        Self::parse(input)
    }
}

impl fmt::Display for FeedUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Error)]
pub enum FeedUrlError {
    #[error("invalid feed URL: {0}")]
    InvalidUrl(#[from] url::ParseError),
    #[error("feed URL must use HTTP or HTTPS")]
    UnsupportedScheme,
}

#[cfg(test)]
mod tests {
    use super::FeedUrl;

    #[test]
    fn feed_url_round_trips_as_a_string() {
        let url = FeedUrl::parse("https://example.org/feed").unwrap();
        let json = serde_json::to_string(&url).unwrap();
        assert_eq!(json, r#""https://example.org/feed""#);
        assert_eq!(serde_json::from_str::<FeedUrl>(&json).unwrap(), url);
    }

    #[test]
    fn deserialization_rejects_non_http_urls() {
        assert!(serde_json::from_str::<FeedUrl>(r#""file:///feed""#).is_err());
    }
}
