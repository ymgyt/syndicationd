use serde::{Deserialize, Serialize};

use crate::feed::FeedUrl;

/// A crawl job was queued for this feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlJobQueued {
    pub feed_url: FeedUrl,
}
