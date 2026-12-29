//! Feed lifecycle registry.
#![allow(async_fn_in_trait)]

pub mod api;
pub mod command;
pub mod config;
pub mod crawl;
pub mod db;
pub mod entry;
pub mod error;
pub mod event;
pub mod feed;
mod handler;
pub mod query;
pub mod registry;
pub mod sqlite;
pub mod subscription;
pub mod timeline;

pub use command::{
    CreateTimelineCommand, CreateTimelineOutput, RequestCrawlCommand, RequestCrawlOutput,
    SubscribeFeedCommand, SubscribeFeedOutput, UnsubscribeFeedCommand, UnsubscribeFeedOutput,
    UpdateTimelineCommand,
};
pub use config::{CrawlDispatchConfig, FeedRegistryConfig, FeedRegistryWorkerConfig};
pub use crawl::request::{CrawlRequestId, CrawlRequestReject};
pub use crawl::worker::{CrawlWorkerFetchConfig, CrawlWorkerPoolConfig, CrawlWorkerQueueConfig};
pub use error::{FeedRegistryError, RegistryDbError, RegistryDbResult};
pub use feed::FeedId;
pub use registry::FeedRegistry;
pub use subscription::{
    FeedSubscriptionAttrs, SubscribeOutcome, SubscriberId, Subscription, SubscriptionKey,
    UnsubscribeOutcome,
};
pub use timeline::TimelineId;
