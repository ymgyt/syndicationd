use std::{fmt, str::FromStr};

use thiserror::Error;
use url::Url;

pub(super) fn is_http(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

/// The HTTP or HTTPS endpoint from which a feed is fetched.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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
