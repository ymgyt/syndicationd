use serde::{
    Deserialize,
    de::value::{Error, StrDeserializer},
};
use synd_feed::feed::service::FeedFetchFailureKind;

mod blob;
mod crawl_request;
mod crawl_result;
mod crawl_state;
mod crawl_target;
mod entry;
mod event_cursor;
mod event_journal;
mod feed;
mod polling;
mod subscription;
mod subscription_request;
mod timeline;

pub(crate) use blob::Blob;
pub(crate) use crawl_request::CrawlRequest;
pub(crate) use crawl_result::{CrawlJobCrawlRequest, CrawlResult};
pub(crate) use crawl_state::CrawlState;
pub(crate) use crawl_target::{CrawlTarget, CrawlTargetState};
pub(crate) use entry::{Entry, FeedEntry};
pub(crate) use event_cursor::EventCursor;
pub(crate) use event_journal::EventJournal;
pub(crate) use feed::{Feed, FeedId};
pub(crate) use polling::PollingPolicy;
pub(crate) use subscription::Subscription;
pub(crate) use subscription_request::{
    RequestState, SubscriptionRequest, SubscriptionRequestCrawl,
};
pub(crate) use timeline::{Timeline, TimelineEntry};

/// Converts a borrowed domain value to its database representation.
pub(crate) trait AsDb {
    type Db;

    fn as_db(&self) -> Self::Db;
}

fn decode_fetch_failure_kind(value: &str) -> Result<FeedFetchFailureKind, Error> {
    FeedFetchFailureKind::deserialize(StrDeserializer::new(value))
}
