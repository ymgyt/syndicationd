use rmcp::model::{ContentBlock, IntoContents};
use synd_client::{FeedUrlError, SyndApiError, payload::ResponseCode};
use synd_runtime::Error as RuntimeError;
use synd_support::html::fetch::ArticleFetchError;
use thiserror::Error;

/// Failures reported to the MCP client as tool errors.
#[derive(Debug, Error)]
pub(crate) enum ToolError {
    #[error(transparent)]
    FetchEntryBody(#[from] ArticleFetchError),
    #[error("first must be between 1 and 100")]
    InvalidPageSize,
    #[error(transparent)]
    InvalidFeedUrl(#[from] FeedUrlError),
    #[error("Subscription change failed: {0:?}")]
    SubscriptionFailed(ResponseCode),
    #[error(transparent)]
    Api(#[from] SyndApiError),
    #[error("MCP session is closed")]
    SessionClosed,
    #[error("Failed to reacquire runtime session")]
    ReacquireSession(#[source] RuntimeError),
}

impl IntoContents for ToolError {
    fn into_contents(self) -> Vec<ContentBlock> {
        let message = match self {
            Self::ReacquireSession(_) | Self::FetchEntryBody(_) => {
                format!("{:#}", anyhow::Error::new(self))
            }
            error => error.to_string(),
        };
        message.into_contents()
    }
}
