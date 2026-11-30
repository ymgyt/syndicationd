mod crawl_state;
mod entry;
mod feed;
mod feed_snapshot;
mod feed_url;
mod subscriber_id;
mod subscription;
mod subscription_list;
mod timeline;
mod timeline_entry;

pub(crate) use crawl_state::CrawlState;
pub(crate) use entry::{Entry, FeedEntry};
pub(crate) use feed::{Feed, FeedPk};
pub(crate) use feed_snapshot::FeedSnapshot;
pub(crate) use feed_url::FeedUrl;
pub(crate) use subscriber_id::SubscriberId;
pub(crate) use subscription::FeedSubscription;
pub(crate) use subscription_list::FeedSubscriptionView;
pub(crate) use timeline::Timeline;
pub(crate) use timeline_entry::{TimelineEntryChangeView, TimelineEntryView};

/// Converts a borrowed domain value to its database representation.
pub(crate) trait AsDb {
    type Db;

    fn as_db(&self) -> Self::Db;
}
