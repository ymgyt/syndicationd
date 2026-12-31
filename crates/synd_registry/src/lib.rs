//! Feed lifecycle registry.
#![allow(async_fn_in_trait)]

pub mod api;
pub mod cel;
pub mod command;
pub mod config;
pub mod crawl;
pub mod entry;
pub mod error;
pub mod feed;
mod handler;
pub mod journal;
pub mod query;
pub mod registry;
pub mod sqlite;
pub mod subscription;
pub mod timeline;

pub use command::{
    CreateTimelineCommand, CreateTimelineOutput, RequestCrawlCommand, RequestCrawlOutput,
    SubscribeCommand, SubscribeFeedOutput, UnsubscribeFeedCommand, UnsubscribeFeedOutput,
    UpdateTimelineCommand,
};
pub use config::{CrawlDispatchConfig, FeedRegistryConfig, FeedRegistryWorkerConfig};
pub use crawl::request::{CrawlRequestId, CrawlRequestReject};
pub use crawl::worker::{CrawlWorkerFetchConfig, CrawlWorkerPoolConfig, CrawlWorkerQueueConfig};
pub use error::{FeedRegistryError, RegistryDbError, RegistryDbResult};
pub use feed::FeedId;
pub use registry::FeedRegistry;
pub use subscription::{SubscribeOutcome, SubscriberId, SubscriptionKey, UnsubscribeOutcome};
pub use timeline::TimelineId;
