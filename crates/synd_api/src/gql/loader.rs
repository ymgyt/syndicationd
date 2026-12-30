use std::collections::HashMap;

use async_graphql::{Error, Result, dataloader::Loader};
use synd_domain::feed::FeedId;
use synd_feed::types::FeedMeta;

use crate::dependency::LiveFeedRegistry;

/// Batches feed lookups shared by the GraphQL schema.
pub(crate) struct FeedLoader(pub(crate) LiveFeedRegistry);

impl Loader<FeedId> for FeedLoader {
    type Value = FeedMeta;
    type Error = Error;

    async fn load(&self, ids: &[FeedId]) -> Result<HashMap<FeedId, FeedMeta>> {
        // A batch can span subscribers, and registry errors can contain feed URLs.
        self.0
            .list_feed_metadata(ids)
            .await
            .map_err(|_| Error::new("Failed to load feed metadata"))
    }
}
