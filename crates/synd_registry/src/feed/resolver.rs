use std::collections::HashSet;

use domain::feed::FeedUrl;

use super::{Feed, FeedId};
use crate::{RegistryDbResult, db::Transaction};

/// Resolves a URL to a registered feed or its ID in the current transaction.
/// An earlier input in the same batch may have inserted a feed that can still roll back.
#[derive(Debug, Clone)]
pub(crate) struct FeedResolver;

impl FeedResolver {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) async fn resolve_url_to_id(
        &self,
        tx: &mut Transaction<'_>,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<FeedId>> {
        tx.find_feed_id(url).await
    }

    /// Returns each registered feed matching any of the supplied URLs once.
    pub(crate) async fn resolve_urls_to_ids(
        &self,
        tx: &mut Transaction<'_>,
        urls: &[FeedUrl],
    ) -> RegistryDbResult<HashSet<FeedId>> {
        tx.find_feed_ids(urls).await
    }

    pub(crate) async fn resolve_url_to_feed(
        &self,
        tx: &mut Transaction<'_>,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<Feed>> {
        tx.find_feed_by_url(url).await
    }
}
