use toasty::{Deferred, Embed, Json, Model, stmt::Timestamp};

use super::{Feed, FeedPk, utc_datetime};
use crate::{
    RegistryDbError, RegistryDbResult,
    crawl::{due::CrawlDueInput, policy::CrawlPolicy, state::CrawlState},
};

/// A feed's subscription-derived crawl policy and pending manual request.
#[derive(Debug, Model)]
#[table = "crawl_target"]
pub(crate) struct CrawlTarget {
    #[key]
    feed_pk: FeedPk,
    #[belongs_to(key = feed_pk, references = pk)]
    feed: Deferred<Feed>,
    pub(crate) state: CrawlTargetState,
    #[column("effective_policy_json", type = text)]
    pub(crate) effective_policy: Option<Json<CrawlPolicy>>,
    pub(crate) manual_requested_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
#[column(type = text)]
pub(crate) enum CrawlTargetState {
    Active,
    Inactive,
}

impl TryFrom<Feed> for CrawlDueInput {
    type Error = RegistryDbError;

    fn try_from(feed: Feed) -> RegistryDbResult<Self> {
        let target = feed
            .target
            .into_inner()
            .ok_or_else(|| toasty::Error::invalid_result("missing active crawl target"))?;
        let policy = target.effective_policy.ok_or_else(|| {
            toasty::Error::invalid_result("active crawl target requires an effective policy")
        })?;
        Ok(Self {
            feed_url: feed.url.try_into().map_err(RegistryDbError::permanent)?,
            polling: policy.0.polling,
            manual_requested_at: target.manual_requested_at.map(utc_datetime),
            state: feed
                .crawl_state
                .into_inner()
                .map(CrawlState::try_from)
                .transpose()?,
        })
    }
}
