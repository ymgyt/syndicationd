use std::{fmt, sync::Arc};

use bon::Builder;
use domain::feed::FeedUrl;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use stdx::time::Clock;
use thiserror::Error;
use uuid::Uuid;

use crate::{
    command::{RequestCrawlCommand, RequestCrawlOutput},
    crawl::target_list::CrawlTarget,
    error::{FeedRegistryError, RegistryDbError},
    handler::{CommandHandler, HandledCommand},
    journal::{CrawlRequestedEvent, InternalEvent},
    sqlite::{Db, Transaction},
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
    requested_at: Timestamp,
}

#[derive(Debug)]
pub(crate) enum CrawlRequestKind {
    Manual,
    Initial,
}

/// An accepted request for a one-off fetch.
#[derive(Debug)]
pub(crate) struct CrawlRequest {
    pub id: CrawlRequestId,
    pub url: FeedUrl,
    pub requested_at: Timestamp,
}

/// Accepts one-off requests inside the caller's write transaction.
#[derive(Clone)]
pub(crate) struct CrawlRequestAcceptor;

impl CrawlRequestAcceptor {
    pub(crate) async fn accept(
        &self,
        tx: &mut Transaction<'_>,
        input: CrawlRequestInput,
    ) -> Result<(CrawlRequestId, InternalEvent), CrawlRequestError> {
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
    fn create(input: CrawlRequestInput) -> (Self, InternalEvent) {
        let event = CrawlRequestedEvent::new(input.url.clone());
        let request = Self {
            id: CrawlRequestId::generate(),
            url: input.url,
            requested_at: input.requested_at,
        };
        (request, InternalEvent::new(input.requested_at, event))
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
    db: Db,
    clock: Arc<dyn Clock>,
    acceptor: CrawlRequestAcceptor,
}

impl CrawlRequestHandler {
    pub(crate) fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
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
                let recorded_events = tx.record_event(event).await?;
                Ok(HandledCommand {
                    output: RequestCrawlOutput { request_id },
                    recorded_events,
                })
            })
            .await
    }
}
