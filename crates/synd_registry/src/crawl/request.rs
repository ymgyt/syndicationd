use std::sync::Arc;

use chrono::{DateTime, Utc};
use synd_feed::types::FeedUrl;
use synd_support::time::Clock;
use thiserror::Error;

use crate::{
    command::{RequestCrawlCommand, RequestCrawlOutput},
    crawl::target_list::{CrawlTarget, CrawlTargetState},
    error::FeedRegistryError,
    event::{CrawlRequestedEvent, RecordedEvents},
    handler::{CommandHandler, HandledCommand},
    sqlite::db2,
};

/// Result of applying a crawl request to current crawl-target state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestCrawlOutcome {
    /// The request was recorded; the scheduler dispatches it immediately.
    Requested,
    /// An earlier manual request is already waiting to be served.
    AlreadyPending,
}

impl RequestCrawlOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::AlreadyPending => "already_pending",
        }
    }
}

/// Domain rejection returned before any state mutation or journal append.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CrawlRequestReject {
    #[error("feed is not an active crawl target: {0}")]
    NotActiveTarget(FeedUrl),
}

/// Effect of requesting a manual crawl on the target.
#[derive(Debug, PartialEq, Eq)]
enum CrawlRequestDecision {
    Requested(CrawlRequestedEvent),
    AlreadyPending,
}

impl CrawlTarget {
    fn request_crawl(
        &mut self,
        now: DateTime<Utc>,
    ) -> Result<CrawlRequestDecision, CrawlRequestReject> {
        if self.state == CrawlTargetState::Inactive {
            return Err(CrawlRequestReject::NotActiveTarget(self.feed_url.clone()));
        }
        if self.manual_requested_at.is_some() {
            return Ok(CrawlRequestDecision::AlreadyPending);
        }
        self.manual_requested_at = Some(now);
        Ok(CrawlRequestDecision::Requested(CrawlRequestedEvent::new(
            self.feed_url.clone(),
        )))
    }
}

/// Handles crawl requests as a pending-request fact on the crawl target.
///
/// The request is served by the scheduler: a pending `manual_requested_at`
/// makes the feed due immediately, and the crawl that serves it clears the
/// fact on completion.
#[derive(Clone)]
pub(crate) struct CrawlRequestHandler {
    db: db2::Db,
    clock: Arc<dyn Clock>,
}

impl CrawlRequestHandler {
    pub(crate) fn new(db: db2::Db, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }
}

impl CommandHandler<RequestCrawlCommand> for CrawlRequestHandler {
    type Output = RequestCrawlOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: RequestCrawlCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let feed_url = command.feed_url;
        let (outcome, recorded_events) = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                let mut target = tx
                    .find_crawl_target(&feed_url)
                    .await?
                    .ok_or(CrawlRequestReject::NotActiveTarget(feed_url))?;
                let now = self.clock.now();
                match target.request_crawl(now)? {
                    CrawlRequestDecision::AlreadyPending => {
                        Ok((RequestCrawlOutcome::AlreadyPending, RecordedEvents::empty()))
                    }
                    CrawlRequestDecision::Requested(event) => {
                        tx.save_manual_request(&target).await?;
                        let recorded = tx.record_event(event, now).await?;
                        Ok((RequestCrawlOutcome::Requested, recorded))
                    }
                }
            })
            .await?;
        Ok(HandledCommand {
            output: RequestCrawlOutput { outcome },
            recorded_events,
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, TimeZone, Utc};

    use super::*;
    use crate::crawl::policy::CrawlPolicy;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 7, 4, 12, 0, 0).unwrap()
    }

    fn feed_url() -> FeedUrl {
        FeedUrl::parse("https://example.com/feed.xml").unwrap()
    }

    fn active_target() -> CrawlTarget {
        CrawlTarget::new(
            feed_url(),
            CrawlTargetState::Active {
                effective_policy: CrawlPolicy::manual(),
            },
        )
    }

    #[test]
    fn rejects_inactive_feed() {
        let result = CrawlTarget::inactive(feed_url()).request_crawl(now());
        assert_eq!(result, Err(CrawlRequestReject::NotActiveTarget(feed_url())));
    }

    #[test]
    fn requests_when_no_manual_request_is_pending() {
        let mut target = active_target();
        let result = target.request_crawl(now());
        assert_eq!(
            result,
            Ok(CrawlRequestDecision::Requested(CrawlRequestedEvent::new(
                feed_url()
            )))
        );
        assert_eq!(target.manual_requested_at, Some(now()));
    }

    #[test]
    fn reports_already_pending_for_outstanding_request() {
        let mut target = active_target();
        target.manual_requested_at = Some(now());
        let result = target.request_crawl(now() + chrono::TimeDelta::minutes(1));
        assert_eq!(result, Ok(CrawlRequestDecision::AlreadyPending));
        assert_eq!(target.manual_requested_at, Some(now()));
    }
}
