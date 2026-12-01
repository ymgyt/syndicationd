use synd_feed::{entry::EntryId, types::TimelineName};

use super::compression::CompressionError;
use crate::{
    FeedRegistryError, RegistryDbError, RegistryDbResult, db::document::DocumentKeyMismatch,
    event::EventEncodingError,
};

pub(crate) type SqliteResult<T> = Result<T, SqliteError>;

/// Error type used inside the `SQLite` registry adapter before crossing the port boundary.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SqliteError {
    #[error(transparent)]
    Sqlx(#[from] sqlx::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Event(#[from] EventEncodingError),
    #[error(transparent)]
    Compression(#[from] CompressionError),
    #[error("decode: {0}")]
    DecodeMessage(String),
    #[error("{entity} not found: {key}")]
    NotFound { entity: &'static str, key: String },
    #[error(transparent)]
    DocumentKeyMismatch(#[from] DocumentKeyMismatch),
    #[error("entry write affected {rows_affected} rows: feed_pk={feed_pk}, entry_id={entry_id}")]
    EntryWriteCount {
        feed_pk: i64,
        entry_id: EntryId,
        rows_affected: u64,
    },
}

impl SqliteError {
    pub(crate) fn decode_message(message: impl Into<String>) -> Self {
        Self::DecodeMessage(message.into())
    }

    pub(crate) fn not_found(entity: &'static str, key: impl Into<String>) -> Self {
        Self::NotFound {
            entity,
            key: key.into(),
        }
    }

    fn is_retryable(&self) -> bool {
        match self {
            Self::Sqlx(err) => sqlx_error_is_retryable(err),
            Self::Json(_)
            | Self::Event(_)
            | Self::Compression(_)
            | Self::DecodeMessage(_)
            | Self::NotFound { .. }
            | Self::DocumentKeyMismatch(_)
            | Self::EntryWriteCount { .. } => false,
        }
    }
}

fn sqlx_error_is_retryable(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(err) => err
            .code()
            .and_then(|code| code.parse::<i32>().ok())
            .is_some_and(sqlite_error_code_is_retryable),
        sqlx::Error::Io(_)
        | sqlx::Error::Tls(_)
        | sqlx::Error::PoolTimedOut
        | sqlx::Error::WorkerCrashed
        | sqlx::Error::BeginFailed => true,
        _ => false,
    }
}

fn sqlite_error_code_is_retryable(extended_code: i32) -> bool {
    const SQLITE_BUSY: i32 = 5;
    const SQLITE_LOCKED: i32 = 6;
    const SQLITE_IOERR: i32 = 10;

    matches!(
        extended_code & 0xff,
        SQLITE_BUSY | SQLITE_LOCKED | SQLITE_IOERR
    )
}

fn sqlite_extended_error_code(err: &toasty::Error) -> Option<i32> {
    use std::error::Error;

    std::iter::successors(err.source(), |&cause| cause.source())
        .find_map(|cause| cause.downcast_ref::<rusqlite::Error>())
        .and_then(rusqlite::Error::sqlite_error)
        .map(|sqlite| sqlite.extended_code)
}

impl FeedRegistryError {
    pub(crate) fn from_timeline_write(err: toasty::Error, name: &TimelineName) -> Self {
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

pub(crate) trait DecodeResultExt<T> {
    fn decode(self) -> SqliteResult<T>;
}

impl<T, E> DecodeResultExt<T> for Result<T, E>
where
    E: std::fmt::Display + Send + Sync + 'static,
{
    fn decode(self) -> SqliteResult<T> {
        self.map_err(|err| SqliteError::decode_message(err.to_string()))
    }
}

pub(crate) trait IntoDbResult<T> {
    fn db(self) -> RegistryDbResult<T>;
}

impl<T> IntoDbResult<T> for SqliteResult<T> {
    fn db(self) -> RegistryDbResult<T> {
        self.map_err(|err| {
            if err.is_retryable() {
                RegistryDbError::retryable(err)
            } else {
                RegistryDbError::permanent(err)
            }
        })
    }
}
