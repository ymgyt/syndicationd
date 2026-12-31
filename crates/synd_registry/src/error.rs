use std::error::Error as StdError;

use synd_domain::timeline::TimelineName;
use thiserror::Error;

use crate::crawl::request::CrawlRequestError;

/// Result type returned by registry storage adapters.
pub type RegistryDbResult<T> = Result<T, RegistryDbError>;

/// Error raised by registry storage operations.
#[derive(Debug, Error)]
pub enum RegistryDbError {
    #[error(transparent)]
    Retryable(Box<dyn StdError + Send + Sync>),
    #[error(transparent)]
    Permanent(Box<dyn StdError + Send + Sync>),
    #[error("registry invariant violated: {0}")]
    Invariant(String),
}

impl RegistryDbError {
    pub fn retryable<E>(err: E) -> Self
    where
        E: StdError + Send + Sync + 'static,
    {
        Self::Retryable(Box::new(err))
    }

    pub fn permanent<E>(err: E) -> Self
    where
        E: StdError + Send + Sync + 'static,
    {
        Self::Permanent(Box::new(err))
    }

    pub fn invariant(message: impl Into<String>) -> Self {
        Self::Invariant(message.into())
    }
}

/// Error returned by registry command and query operations.
#[derive(Debug, Error)]
pub enum FeedRegistryError {
    #[error(transparent)]
    InvalidTimelineFilter(#[from] crate::timeline::FilterCompileError),
    #[error("timeline name already exists for this subscriber: {name}")]
    TimelineNameAlreadyExists { name: TimelineName },
    #[error("timeline not found: {timeline_id}")]
    TimelineNotFound {
        timeline_id: crate::timeline::TimelineId,
    },
    #[error(transparent)]
    Db(#[from] RegistryDbError),
    #[error(transparent)]
    Rejected(#[from] crate::subscription::SubscriptionReject),
    #[error(transparent)]
    CrawlRequestRejected(#[from] crate::crawl::request::CrawlRequestReject),
}

impl From<CrawlRequestError> for FeedRegistryError {
    fn from(err: CrawlRequestError) -> Self {
        match err {
            CrawlRequestError::Rejected(reason) => reason.into(),
            CrawlRequestError::Db(err) => err.into(),
        }
    }
}
