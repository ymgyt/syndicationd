use synd_domain::subscription::CrawlPolicy;
use toasty::{Deferred, Embed, Json, Model};

use super::{Feed, FeedId};

/// A feed's subscription-derived crawl policy.
#[derive(Debug, Model)]
#[table = "crawl_target"]
pub(crate) struct CrawlTarget {
    #[key]
    feed_id: FeedId,
    #[belongs_to(key = feed_id, references = id)]
    pub(crate) feed: Deferred<Feed>,
    pub(crate) state: CrawlTargetState,
    #[column("effective_policy_json", type = text)]
    pub(crate) effective_policy: Option<Json<CrawlPolicy>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
#[column(type = text)]
pub(crate) enum CrawlTargetState {
    Active,
    Inactive,
}
