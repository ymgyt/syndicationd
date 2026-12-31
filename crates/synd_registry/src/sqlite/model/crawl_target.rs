use toasty::{Deferred, Embed, Model};

use super::{Feed, FeedId, PollingPolicy};

/// A feed's subscription-derived crawl policy.
#[derive(Debug, Model)]
#[table = "crawl_target"]
pub(crate) struct CrawlTarget {
    #[key]
    feed_id: FeedId,
    #[belongs_to(key = feed_id, references = id)]
    pub(crate) feed: Deferred<Feed>,
    pub(crate) state: CrawlTargetState,
    pub(crate) effective_policy: Option<PollingPolicy>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
#[column(type = text)]
pub(crate) enum CrawlTargetState {
    Active,
    Inactive,
}
