use synd_feed::{
    entry::Entry,
    types::{FeedMeta, SubscriptionLabels},
};
use toasty::{Json, Model};

use super::{EntryId, FeedUrl, SubscriberId};

/// An entry with its feed metadata and the subscriber's labels for that feed.
// TODO: Preserve the view DDL from migration 0011 when switching migration generators (#485).
#[derive(Debug, Model)]
#[table = "subscribed_entry"]
#[key(subscriber_id, entry_id)]
pub(crate) struct SubscribedEntryView {
    subscriber_id: SubscriberId,
    pub(crate) entry_id: EntryId,
    #[column(type = text)]
    pub(crate) entry: Json<Entry>,
    pub(crate) feed_url: FeedUrl,
    #[column(type = text)]
    pub(crate) feed_meta: Json<FeedMeta>,
    #[column(type = text)]
    pub(crate) subscription_labels: Json<SubscriptionLabels>,
}
