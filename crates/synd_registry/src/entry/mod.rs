mod reconciliation;

use synd_feed::{
    entry::{Entry, EntryId},
    types::{FeedMeta, FeedUrl, SubscriptionLabels},
};

use crate::{
    RegistryDbError,
    db::{document::verify_document_key, model::SubscribedEntryView},
};

pub(crate) use reconciliation::EntryChange;
pub use reconciliation::{Change, Changes, Entries};

/// A stored entry, its source feed metadata, and the subscriber's labels for that feed.
#[derive(Debug, Clone)]
pub struct SubscribedEntry {
    pub entry: Entry,
    pub feed_meta: FeedMeta,
    pub subscription_labels: SubscriptionLabels,
}

impl TryFrom<SubscribedEntryView> for SubscribedEntry {
    type Error = RegistryDbError;

    fn try_from(stored: SubscribedEntryView) -> Result<Self, Self::Error> {
        let entry_id = EntryId::try_from(stored.entry_id).map_err(RegistryDbError::permanent)?;
        let entry = stored.entry.0;
        verify_document_key("entry id", &entry_id, entry.id())
            .map_err(RegistryDbError::permanent)?;
        let feed_url = FeedUrl::try_from(stored.feed_url).map_err(RegistryDbError::permanent)?;
        let feed_meta = stored.feed_meta.0;
        verify_document_key("feed URL", &feed_url, feed_meta.url())
            .map_err(RegistryDbError::permanent)?;
        Ok(Self {
            entry,
            feed_meta,
            subscription_labels: stored.subscription_labels.0,
        })
    }
}
