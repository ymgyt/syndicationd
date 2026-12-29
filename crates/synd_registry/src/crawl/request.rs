use std::{fmt, sync::Arc};

use bon::Builder;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use synd_feed::types::FeedUrl;
use synd_support::time::Clock;
use thiserror::Error;
use uuid::Uuid;

use crate::{
    command::{RequestCrawlCommand, RequestCrawlOutput},
    crawl::target_list::CrawlTarget,
    error::{FeedRegistryError, RegistryDbError},
    event::CrawlRequestedEvent,
    handler::{CommandHandler, HandledCommand},
    sqlite::db2,
};

/// Identifies one request across scheduling and completion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, derive_more::From, Serialize, Deserialize)]
pub struct CrawlRequestId(Uuid);

impl CrawlRequestId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    pub(crate) fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl fmt::Display for CrawlRequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Input for accepting a one-off crawl request.
#[derive(Debug, Builder)]
pub(crate) struct CrawlRequestInput {
    url: FeedUrl,
    kind: CrawlRequestKind,
    requested_at: DateTime<Utc>,
}

#[derive(Debug)]
pub(crate) enum CrawlRequestKind {
    Manual,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "pending SubscriptionProj integration")
    )]
    Initial,
}

/// An accepted request for a one-off fetch.
#[derive(Debug)]
pub(crate) struct CrawlRequest {
    pub id: CrawlRequestId,
    pub url: FeedUrl,
    pub requested_at: DateTime<Utc>,
}

/// Accepts one-off requests inside the caller's write transaction.
#[derive(Clone)]
pub(crate) struct CrawlRequestAcceptor;

impl CrawlRequestAcceptor {
    pub(crate) async fn accept(
        &self,
        tx: &mut db2::Transaction<'_>,
        input: CrawlRequestInput,
    ) -> Result<(CrawlRequestId, CrawlRequestedEvent), CrawlRequestError> {
        match input.kind {
            CrawlRequestKind::Manual => {
                let target = tx.find_crawl_target(&input.url).await?;
                if !target.as_ref().is_some_and(CrawlTarget::is_active) {
                    return Err(CrawlRequestReject::NotActiveTarget(input.url).into());
                }
            }
            CrawlRequestKind::Initial => {}
        }
        let (request, event) = CrawlRequest::create(input);
        tx.insert_crawl_request(&request).await?;
        Ok((request.id, event))
    }
}

impl CrawlRequest {
    fn create(input: CrawlRequestInput) -> (Self, CrawlRequestedEvent) {
        let event = CrawlRequestedEvent::new(input.url.clone());
        let request = Self {
            id: CrawlRequestId::generate(),
            url: input.url,
            requested_at: input.requested_at,
        };
        (request, event)
    }
}

/// Failures when accepting a one-off crawl request.
#[derive(Debug, Error)]
pub(crate) enum CrawlRequestError {
    #[error(transparent)]
    Rejected(#[from] CrawlRequestReject),
    #[error(transparent)]
    Db(#[from] RegistryDbError),
}

/// Domain rejection returned before any state mutation or journal append.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CrawlRequestReject {
    #[error("feed is not an active crawl target: {0}")]
    NotActiveTarget(FeedUrl),
}

/// Records manual requests and their events in the same transaction.
#[derive(Clone)]
pub(crate) struct CrawlRequestHandler {
    db: db2::Db,
    clock: Arc<dyn Clock>,
    acceptor: CrawlRequestAcceptor,
}

impl CrawlRequestHandler {
    pub(crate) fn new(db: db2::Db, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            clock,
            acceptor: CrawlRequestAcceptor,
        }
    }
}

impl CommandHandler<RequestCrawlCommand> for CrawlRequestHandler {
    type Output = RequestCrawlOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: RequestCrawlCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        self.db
            .with_write_tx(async |tx| {
                let now = self.clock.now();
                let request = CrawlRequestInput::builder()
                    .url(command.feed_url)
                    .kind(CrawlRequestKind::Manual)
                    .requested_at(now)
                    .build();
                let (request_id, event) = self.acceptor.accept(tx, request).await?;
                let recorded_events = tx.record_event(event, now).await?;
                Ok(HandledCommand {
                    output: RequestCrawlOutput { request_id },
                    recorded_events,
                })
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::{path::Path, sync::Arc};

    use chrono::Utc;
    use synd_feed::types::FeedUrl;
    use synd_support::time::SystemClock;

    use super::{
        CrawlRequestAcceptor, CrawlRequestHandler, CrawlRequestInput, CrawlRequestKind,
        CrawlRequestReject,
    };
    use crate::{
        FeedRegistryError, RequestCrawlCommand, handler::CommandHandler,
        sqlite::SqliteFeedRegistryDb,
    };

    #[tokio::test]
    async fn manual_request_rejects_unknown_url_without_saving() -> anyhow::Result<()> {
        let db = SqliteFeedRegistryDb::migrate_and_open(Path::new(":memory:")).await?;
        let handler = CrawlRequestHandler::new(db.db2.clone(), Arc::new(SystemClock));
        let url = FeedUrl::parse("https://example.org/feed")?;
        let result = handler
            .handle(RequestCrawlCommand {
                feed_url: url.clone(),
            })
            .await;
        assert!(matches!(
            result,
            Err(FeedRegistryError::CrawlRequestRejected(CrawlRequestReject::NotActiveTarget(rejected))) if rejected == url
        ));
        let pending = db
            .db2
            .with_read_tx(async |tx| tx.pending_crawl_requests().await)
            .await?;
        assert!(pending.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn initial_request_accepts_unknown_url() -> anyhow::Result<()> {
        let db = SqliteFeedRegistryDb::migrate_and_open(Path::new(":memory:")).await?;
        let url = FeedUrl::parse("https://example.org/feed")?;
        let now = Utc::now();
        let request = CrawlRequestInput::builder()
            .url(url.clone())
            .kind(CrawlRequestKind::Initial)
            .requested_at(now)
            .build();
        let (id, event) = db
            .db2
            .with_write_tx(async |tx| CrawlRequestAcceptor.accept(tx, request).await)
            .await?;
        assert_eq!(event.feed_url, url);
        let pending = db
            .db2
            .with_read_tx(async |tx| tx.pending_crawl_requests().await)
            .await?;
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, id);
        assert_eq!(pending[0].url, url);
        assert_eq!(
            pending[0].requested_at.timestamp_micros(),
            now.timestamp_micros()
        );
        Ok(())
    }
}
