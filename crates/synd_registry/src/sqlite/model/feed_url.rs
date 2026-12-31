use synd_domain::feed;
use synd_feed::types;
use toasty::Embed;

/// A feed endpoint stored in the existing SQLite TEXT column.
#[derive(Debug, Clone, PartialEq, Eq, Embed)]
pub(crate) struct FeedUrl(String);

impl From<&feed::FeedUrl> for FeedUrl {
    fn from(url: &feed::FeedUrl) -> Self {
        Self(url.as_str().to_owned())
    }
}

impl From<&types::FeedUrl> for FeedUrl {
    fn from(url: &types::FeedUrl) -> Self {
        Self(url.as_str().to_owned())
    }
}

impl TryFrom<FeedUrl> for types::FeedUrl {
    type Error = types::FeedUrlError;

    fn try_from(url: FeedUrl) -> Result<Self, Self::Error> {
        Self::parse(&url.0)
    }
}
