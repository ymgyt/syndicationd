use std::collections::HashMap;

use async_graphql::{Error, Result, dataloader::Loader};
use synd_feed::types::{FeedMeta, FeedUrl};

use crate::dependency::LiveFeedRegistry;

/// Batches feed lookups shared by the GraphQL schema.
pub(crate) struct FeedLoader(pub(crate) LiveFeedRegistry);

impl Loader<FeedUrl> for FeedLoader {
    type Value = FeedMeta;
    type Error = Error;

    async fn load(&self, urls: &[FeedUrl]) -> Result<HashMap<FeedUrl, FeedMeta>> {
        // A batch can span subscribers, and registry errors can contain feed URLs.
        self.0
            .list_feed_metadata(urls)
            .await
            .map_err(|_| Error::new("Failed to load feed metadata"))
    }
}
