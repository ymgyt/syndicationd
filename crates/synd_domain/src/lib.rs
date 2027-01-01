//! Shared domain types and rules for syndicationd.

#![expect(
    clippy::redundant_feature_names,
    reason = "The test-support feature exposes the test_support module to other crates."
)]

pub mod entity;
pub mod event;
pub mod feed;
pub mod labels;
mod macros;
pub mod subscription;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod timeline;

pub use feed::{
    Feed, FeedId,
    entry::{Entry, EntryId},
};
pub use subscription::{Subscription, SubscriptionId};
pub use timeline::{Timeline, TimelineId};
