use synd_feed::types::FeedUrl;

use super::Feed;
use crate::{RegistryDbResult, sqlite::db2::Transaction};

/// Resolves a URL to a registered feed without creating one.
#[derive(Debug, Clone, Default)]
pub(crate) struct FeedResolver;

impl FeedResolver {
    pub(crate) async fn resolve_url(
        &self,
        tx: &mut Transaction<'_>,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<Feed>> {
        Ok(tx
            .find_feed(url)
            .await?
            .map(|(id, meta)| Feed::restore(id, meta)))
    }
}
