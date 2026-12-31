use synd_domain::feed::FeedUrl;

use super::FeedId;
use crate::{RegistryDbResult, sqlite::Transaction};

/// Resolves a registered feed's URL to its identity.
#[derive(Debug, Clone)]
pub(crate) struct FeedResolver;

impl FeedResolver {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) async fn resolve_url(
        &self,
        tx: &mut Transaction<'_>,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<FeedId>> {
        // An earlier input in this batch may have inserted the feed.
        // Caching its ID here would let it survive a rollback.
        tx.find_feed_id(url).await
    }
}
