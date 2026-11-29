mod entry_id;
mod feed;
mod feed_url;
mod subscribed_entry;
mod subscriber_id;
mod subscription;
mod subscription_list;
mod timeline;

pub(crate) use entry_id::EntryId;
pub(crate) use feed::{Feed, FeedPk};
pub(crate) use feed_url::FeedUrl;
pub(crate) use subscribed_entry::SubscribedEntryView;
pub(crate) use subscriber_id::SubscriberId;
pub(crate) use subscription::FeedSubscription;
pub(crate) use subscription_list::FeedSubscriptionView;
pub(crate) use timeline::Timeline;

/// Converts a borrowed domain value to its database representation.
pub(crate) trait AsDb {
    type Db;

    fn as_db(&self) -> Self::Db;
}
