use crate::sqlite::error::sqlite_error_code_is_retryable;
use crate::{FeedRegistryError, RegistryDbError};
use synd_feed::types::TimelineName;

fn sqlite_extended_error_code(err: &toasty::Error) -> Option<i32> {
    use std::error::Error;

    std::iter::successors(err.source(), |&cause| cause.source())
        .find_map(|cause| cause.downcast_ref::<rusqlite::Error>())
        .and_then(rusqlite::Error::sqlite_error)
        .map(|sqlite| sqlite.extended_code)
}

impl FeedRegistryError {
    pub(super) fn from_timeline_write(err: toasty::Error, name: &TimelineName) -> Self {
        // (subscriber_id, name) is the timeline table's only UNIQUE constraint.
        if sqlite_extended_error_code(&err) == Some(rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE) {
            Self::TimelineNameAlreadyExists { name: name.clone() }
        } else {
            err.into()
        }
    }
}

impl From<toasty::Error> for RegistryDbError {
    fn from(err: toasty::Error) -> Self {
        if err.is_connection_lost()
            || err.is_connection_pool()
            || err.is_transaction_timeout()
            || err.is_serialization_failure()
            || sqlite_extended_error_code(&err).is_some_and(sqlite_error_code_is_retryable)
        {
            Self::retryable(err)
        } else {
            Self::permanent(err)
        }
    }
}

impl From<toasty::Error> for FeedRegistryError {
    fn from(err: toasty::Error) -> Self {
        Self::Db(RegistryDbError::from(err))
    }
}
