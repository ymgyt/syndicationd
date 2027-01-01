use std::sync::Arc;

use async_graphql::Error;
use protocol::graphql::{ErrorCode, ErrorExtensions};
use registry::{FeedRegistryError, journal::ClassifyError, subscription::SubscriptionReject};
use serde_json::{from_value, to_value};

/// Exposes a registry failure without disclosing feed URLs or storage details.
pub(super) fn registry_error(error: FeedRegistryError) -> Error {
    let (code, message) = match error {
        FeedRegistryError::InvalidTimelineFilter(_) => {
            (ErrorCode::InvalidInput, "Invalid timeline filter")
        }
        FeedRegistryError::TimelineNameAlreadyExists { .. } => (
            ErrorCode::TimelineNameAlreadyExists,
            "Timeline name already exists",
        ),
        FeedRegistryError::TimelineNotFound { .. } => {
            (ErrorCode::TimelineNotFound, "Timeline not found")
        }
        FeedRegistryError::Rejected(SubscriptionReject::Conflict(_)) => (
            ErrorCode::SubscriptionConflict,
            "Subscription already exists or is pending with different settings",
        ),
        FeedRegistryError::Rejected(SubscriptionReject::NotSubscribed(_)) => {
            (ErrorCode::NotSubscribed, "Subscription not found")
        }
        FeedRegistryError::CrawlRequestRejected(_) => (
            ErrorCode::InvalidInput,
            "Feed is not an active crawl target",
        ),
        FeedRegistryError::Db(_) => (ErrorCode::Internal, "Registry operation failed"),
    };

    let mut response = Error::new(message);
    let retryable = if let FeedRegistryError::Db(source) = error {
        let retryable = source.is_retryable();
        // GraphQL retains the source for server diagnostics but never serializes it.
        response.source = Some(Arc::new(source));
        retryable
    } else {
        false
    };
    response.extensions = Some(
        to_value(ErrorExtensions { code, retryable })
            .and_then(from_value)
            .expect("GraphQL error extensions serialize to an object"),
    );
    response
}
