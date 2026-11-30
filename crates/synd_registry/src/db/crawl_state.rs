use synd_feed::feed::service::{FeedFetchFailureKind, FeedHttpStatus, FeedParseErrorKind};

use crate::{
    RegistryDbError,
    crawl::state::{CrawlHealth, CrawlHttpErrorKind, CrawlStateError, FailureStreak},
};

#[derive(Debug, thiserror::Error)]
pub(crate) enum InvalidCrawlState {
    #[error("crawl state http status out of range: {0}")]
    HttpStatus(i64),
    #[error("crawl state failure streak must be non-negative: {0}")]
    FailureStreak(i64),
    #[error("unknown crawl state error kind: {0}")]
    ErrorKind(String),
}

impl From<InvalidCrawlState> for RegistryDbError {
    fn from(error: InvalidCrawlState) -> Self {
        Self::permanent(error)
    }
}

pub(crate) fn decode_http_status(
    value: Option<i64>,
) -> Result<Option<FeedHttpStatus>, InvalidCrawlState> {
    value
        .map(|status| {
            u16::try_from(status)
                .map(FeedHttpStatus::new)
                .map_err(|_| InvalidCrawlState::HttpStatus(status))
        })
        .transpose()
}

pub(crate) fn decode_health(value: i64) -> Result<CrawlHealth, InvalidCrawlState> {
    let count = u64::try_from(value).map_err(|_| InvalidCrawlState::FailureStreak(value))?;
    Ok(CrawlHealth {
        failure_streak: FailureStreak::new(count),
    })
}

pub(crate) fn decode_error(
    value: Option<&str>,
) -> Result<Option<CrawlStateError>, InvalidCrawlState> {
    let Some(value) = value else { return Ok(None) };
    Ok(Some(match value {
        "fetch_connect" => CrawlStateError::fetch(FeedFetchFailureKind::Connect),
        "fetch_timeout" => CrawlStateError::fetch(FeedFetchFailureKind::Timeout),
        "fetch_request" => CrawlStateError::fetch(FeedFetchFailureKind::Request),
        "fetch_body" => CrawlStateError::fetch(FeedFetchFailureKind::Body),
        "fetch_too_large" => CrawlStateError::fetch(FeedFetchFailureKind::TooLarge),
        "fetch_unsupported" => CrawlStateError::fetch(FeedFetchFailureKind::Unsupported),
        "fetch_other" => CrawlStateError::fetch(FeedFetchFailureKind::Other),
        "http_rate_limited" => CrawlStateError::http(CrawlHttpErrorKind::RateLimited),
        "http_unavailable" => CrawlStateError::http(CrawlHttpErrorKind::Unavailable),
        "http_not_found" => CrawlStateError::http(CrawlHttpErrorKind::NotFound),
        "http_gone" => CrawlStateError::http(CrawlHttpErrorKind::Gone),
        "http_client_error" => CrawlStateError::http(CrawlHttpErrorKind::ClientError),
        "http_server_error" => CrawlStateError::http(CrawlHttpErrorKind::ServerError),
        "http_unexpected_status" => CrawlStateError::http(CrawlHttpErrorKind::UnexpectedStatus),
        "parse_invalid_feed" => CrawlStateError::parse(FeedParseErrorKind::InvalidFeed),
        "parse_io" => CrawlStateError::parse(FeedParseErrorKind::Io),
        "parse_json_format" => CrawlStateError::parse(FeedParseErrorKind::JsonFormat),
        "parse_json_unsupported_version" => {
            CrawlStateError::parse(FeedParseErrorKind::JsonUnsupportedVersion)
        }
        "parse_xml_format" => CrawlStateError::parse(FeedParseErrorKind::XmlFormat),
        value => return Err(InvalidCrawlState::ErrorKind(value.to_owned())),
    }))
}

#[cfg(test)]
mod tests {
    use synd_feed::feed::service::{FeedFetchFailureKind, FeedParseErrorKind};

    use super::decode_error;
    use crate::crawl::state::{CrawlHttpErrorKind, CrawlStateError, CrawlStateErrorKind};

    #[test]
    fn crawl_state_error_kind_round_trips() {
        let cases = [
            CrawlStateErrorKind::Fetch(FeedFetchFailureKind::Connect),
            CrawlStateErrorKind::Fetch(FeedFetchFailureKind::Timeout),
            CrawlStateErrorKind::Fetch(FeedFetchFailureKind::Request),
            CrawlStateErrorKind::Fetch(FeedFetchFailureKind::Body),
            CrawlStateErrorKind::Fetch(FeedFetchFailureKind::TooLarge),
            CrawlStateErrorKind::Fetch(FeedFetchFailureKind::Unsupported),
            CrawlStateErrorKind::Fetch(FeedFetchFailureKind::Other),
            CrawlStateErrorKind::Http(CrawlHttpErrorKind::RateLimited),
            CrawlStateErrorKind::Http(CrawlHttpErrorKind::Unavailable),
            CrawlStateErrorKind::Http(CrawlHttpErrorKind::NotFound),
            CrawlStateErrorKind::Http(CrawlHttpErrorKind::Gone),
            CrawlStateErrorKind::Http(CrawlHttpErrorKind::ClientError),
            CrawlStateErrorKind::Http(CrawlHttpErrorKind::ServerError),
            CrawlStateErrorKind::Http(CrawlHttpErrorKind::UnexpectedStatus),
            CrawlStateErrorKind::Parse(FeedParseErrorKind::InvalidFeed),
            CrawlStateErrorKind::Parse(FeedParseErrorKind::Io),
            CrawlStateErrorKind::Parse(FeedParseErrorKind::JsonFormat),
            CrawlStateErrorKind::Parse(FeedParseErrorKind::JsonUnsupportedVersion),
            CrawlStateErrorKind::Parse(FeedParseErrorKind::XmlFormat),
        ];

        for case in cases {
            let encoded = case.to_string();
            assert_eq!(
                decode_error(Some(&encoded)).unwrap(),
                Some(CrawlStateError { kind: case })
            );
        }
    }
}
