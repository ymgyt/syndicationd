use std::fmt;

use serde::{Deserialize, Serialize};
use synd_feed::types::FeedMeta;
use uuid::Uuid;

use crate::event::{FeedChangedEvent, FeedDiscoveredEvent};

mod pipeline;
mod projection;
pub mod query;
mod resolver;
mod source;
mod update;

pub use projection::FeedProj;
pub(crate) use resolver::FeedResolver;
pub(crate) use source::FeedSource;
pub use update::{FeedUpdate, FeedUpdateError};

/// A registered feed and its latest metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    id: FeedId,
    meta: FeedMeta,
}

impl Feed {
    fn restore(id: FeedId, meta: FeedMeta) -> Self {
        Self { id, meta }
    }

    fn create(meta: FeedMeta) -> (Self, FeedDiscoveredEvent) {
        let id = FeedId::generate();
        let event = FeedDiscoveredEvent {
            feed_id: id,
            feed_url: meta.url().clone(),
        };
        (Self { id, meta }, event)
    }

    fn update(mut self, meta: FeedMeta) -> (Self, Option<FeedChangedEvent>) {
        if self.meta == meta {
            return (self, None);
        }
        self.meta = meta;
        let event = FeedChangedEvent {
            feed_id: self.id,
            feed_url: self.meta.url().clone(),
        };
        (self, Some(event))
    }

    pub(crate) fn id(&self) -> FeedId {
        self.id
    }

    pub(crate) fn meta(&self) -> &FeedMeta {
        &self.meta
    }
}

/// Stable identity of a registered feed, shared by all its subscribers.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type, derive_more::From,
)]
#[sqlx(transparent)]
pub struct FeedId(Uuid);

impl FeedId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    pub(crate) fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl fmt::Display for FeedId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
