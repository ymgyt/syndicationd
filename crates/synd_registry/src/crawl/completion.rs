use std::time::Duration;

use feed::feed::service::{FeedConditionalFetch, FeedService};
use jiff::{Timestamp, fmt::rfc2822};

use super::{
    result::{CrawlOutcome, CrawlResponse, CrawlResult},
    state::{CrawlHealth, CrawlHttpErrorKind, CrawlState, CrawlStateError, LastCrawlResult},
};
use crate::journal::{FeedFetchedEvent, InternalEvent};

/// Crawl state and optional feed fetch event derived from one recorded HTTP result.
pub(super) struct CrawlCompletion {
    pub state: CrawlState,
    pub fetched: Option<InternalEvent>,
}

impl CrawlCompletion {
    pub(super) fn classify(
        result: CrawlResult,
        previous: Option<&CrawlState>,
        body: Option<&[u8]>,
    ) -> Self {
        let CrawlResult {
            job_id,
            feed_url,
            started_at,
            finished_at,
            mut conditional,
            outcome,
        } = result;
        let mut fetched = None;
        let (response, error) = match outcome {
            CrawlOutcome::Fetched {
                response,
                body: body_blob,
            } => {
                let error = match body {
                    Some(bytes) => match FeedService::validate_body(&feed_url, bytes) {
                        Ok(()) => {
                            conditional = response.validators();
                            let event = FeedFetchedEvent {
                                job_id,
                                feed_url: feed_url.clone(),
                                fetched_at: finished_at,
                                body_blob,
                            };
                            fetched = Some(InternalEvent::new(finished_at, event));
                            None
                        }
                        Err(error) => {
                            // A validator for an invalid document could turn the next fetch into a 304.
                            conditional = FeedConditionalFetch::default();
                            Some(CrawlStateError::parse(error.kind))
                        }
                    },
                    None => Some(response.http_error()),
                };
                (Some(response), error)
            }
            CrawlOutcome::NotModified(response) => {
                let valid = (conditional.etag.is_some() || conditional.last_modified.is_some())
                    && previous.is_some_and(|state| state.conditional == conditional);
                let error = if valid {
                    conditional.etag = response.etag.clone().or(conditional.etag);
                    conditional.last_modified =
                        response.last_modified.clone().or(conditional.last_modified);
                    None
                } else {
                    conditional = FeedConditionalFetch::default();
                    Some(response.http_error())
                };
                (Some(response), error)
            }
            CrawlOutcome::BodyReadFailed { response, failure } => {
                (Some(response), Some(CrawlStateError::fetch(failure.kind)))
            }
            CrawlOutcome::FetchFailed(failure) => {
                (None, Some(CrawlStateError::fetch(failure.kind)))
            }
        };

        let last = LastCrawlResult {
            started_at,
            finished_at,
            http_status: response.as_ref().map(|response| response.status),
            retry_after: response
                .as_ref()
                .and_then(|response| response.retry_after_at(finished_at)),
            error,
        };
        let health = CrawlHealth::for_last_result(&last, previous);
        Self {
            state: CrawlState {
                feed_url,
                last,
                health,
                conditional,
            },
            fetched,
        }
    }
}

impl CrawlResponse {
    fn validators(&self) -> FeedConditionalFetch {
        FeedConditionalFetch {
            etag: self.etag.clone(),
            last_modified: self.last_modified.clone(),
        }
    }

    fn http_error(&self) -> CrawlStateError {
        CrawlStateError::http(CrawlHttpErrorKind::from_status(self.status))
    }

    fn retry_after_at(&self, finished_at: Timestamp) -> Option<Timestamp> {
        self.retry_after
            .as_deref()
            .and_then(|value| parse_retry_after(value, finished_at))
    }
}

fn parse_retry_after(value: &str, base: Timestamp) -> Option<Timestamp> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return base.checked_add(Duration::from_secs(seconds)).ok();
    }

    rfc2822::DateTimeParser::new().parse_timestamp(value).ok()
}
