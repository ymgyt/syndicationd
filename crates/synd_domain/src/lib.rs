//! Shared domain types and rules for syndicationd.

pub mod entity;
pub mod event;
pub mod feed;
pub mod labels;
mod macros;
pub mod subscription;
pub mod timeline;

pub use feed::{
    Feed, FeedId,
    entry::{Entry, EntryId},
};
pub use subscription::{Subscription, SubscriptionId};
pub use timeline::{Timeline, TimelineId};
