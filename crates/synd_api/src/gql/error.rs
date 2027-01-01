use std::sync::Arc;

use async_graphql::{
    Error, ErrorExtensionValues, InputType, InputValueError, Name, Value, to_value,
};
use protocol::graphql::{ErrorCode, ErrorExtensions};
use registry::{FeedRegistryError, journal::ClassifyError, subscription::SubscriptionReject};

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
        FeedRegistryError::Db(source) => {
            let mut response = graphql_error(
                ErrorCode::Internal,
                "Registry operation failed",
                source.is_retryable(),
            );
            // GraphQL retains the source for server diagnostics but never serializes it.
            response.source = Some(Arc::new(source));
            return response;
        }
    };

    graphql_error(code, message, false)
}

/// Reports invalid resolver input without echoing the supplied value.
pub(super) fn invalid_input(message: &'static str) -> Error {
    graphql_error(ErrorCode::InvalidInput, message, false)
}

fn graphql_error(code: ErrorCode, message: &'static str, retryable: bool) -> Error {
    let mut response = Error::new(message);
    let mut extensions = ErrorExtensionValues::default();
    for (name, value) in extension_fields(code, retryable) {
        extensions.set(name, value);
    }
    response.extensions = Some(extensions);
    response
}

pub(super) fn invalid_scalar<T: InputType>(message: &'static str) -> InputValueError<T> {
    let mut error = InputValueError::custom(message);
    for (name, value) in extension_fields(ErrorCode::InvalidInput, false) {
        error = error.with_extension(name, value);
    }
    error
}

fn extension_fields(code: ErrorCode, retryable: bool) -> impl Iterator<Item = (Name, Value)> {
    let Value::Object(fields) = to_value(ErrorExtensions { code, retryable })
        .expect("GraphQL error extensions are serializable")
    else {
        unreachable!("GraphQL error extensions serialize to an object")
    };
    fields.into_iter()
}
