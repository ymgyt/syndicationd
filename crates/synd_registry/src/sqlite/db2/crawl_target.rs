use synd_feed::types::FeedUrl;
use toasty::Json;

use super::{Transaction, model};
use crate::{
    RegistryDbError, RegistryDbResult,
    crawl::{
        due::CrawlDueInput,
        policy::CrawlPolicy,
        state::CrawlState,
        target_list::{CrawlTarget, CrawlTargetState},
    },
};

impl Transaction<'_> {
    pub(crate) async fn active_crawl_targets(&mut self) -> RegistryDbResult<Vec<CrawlDueInput>> {
        let fields = model::Feed::fields();
        let mut page = model::Feed::filter(fields.target().state().is_active())
            .include(fields.target())
            .include(fields.crawl_state())
            .order_by(fields.url().asc())
            .paginate(1_000)
            .exec(&mut self.inner)
            .await?;

        let mut targets = Vec::new();
        loop {
            for feed in page.items.drain(..) {
                targets.push(CrawlDueInput::try_from(feed)?);
            }
            let Some(next) = page.next(&mut self.inner).await? else {
                return Ok(targets);
            };
            page = next;
        }
    }

    pub(crate) async fn find_crawl_target(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<CrawlTarget>> {
        let fields = model::CrawlTarget::fields();
        model::CrawlTarget::filter(fields.feed().url().eq(model::FeedUrl::from(url)))
            .include(fields.feed())
            .first()
            .exec(&mut self.inner)
            .await?
            .map(CrawlTarget::try_from)
            .transpose()
    }

    pub(crate) async fn save_crawl_target_state(
        &mut self,
        url: &FeedUrl,
        state: &CrawlTargetState,
    ) -> RegistryDbResult<()> {
        let feed_pk = model::Feed::filter_by_url(model::FeedUrl::from(url))
            .select(model::Feed::fields().pk())
            .one()
            .exec(&mut self.inner)
            .await?;
        let (state, policy) = match state {
            CrawlTargetState::Active { effective_policy } => (
                model::CrawlTargetState::Active,
                Some(Json(*effective_policy)),
            ),
            CrawlTargetState::Inactive => (model::CrawlTargetState::Inactive, None),
        };
        model::CrawlTarget::upsert_by_feed_pk(feed_pk)
            .state(state)
            .effective_policy(policy)
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }
}

impl TryFrom<model::CrawlTarget> for CrawlTarget {
    type Error = RegistryDbError;

    fn try_from(target: model::CrawlTarget) -> RegistryDbResult<Self> {
        if target.feed.is_unloaded() {
            return Err(RegistryDbError::invariant(
                "crawl target feed was not loaded",
            ));
        }
        let feed = target.feed.into_inner();
        Ok(Self {
            feed_url: FeedUrl::try_from(feed.url).map_err(RegistryDbError::permanent)?,
            state: decode_target_state(target.state, target.effective_policy)?,
        })
    }
}

fn decode_target_state(
    state: model::CrawlTargetState,
    policy: Option<Json<CrawlPolicy>>,
) -> RegistryDbResult<CrawlTargetState> {
    match (state, policy) {
        (model::CrawlTargetState::Active, Some(policy)) => Ok(CrawlTargetState::Active {
            effective_policy: policy.0,
        }),
        (model::CrawlTargetState::Inactive, None) => Ok(CrawlTargetState::Inactive),
        (model::CrawlTargetState::Active, None) => Err(RegistryDbError::invariant(
            "active crawl target requires an effective policy",
        )),
        (model::CrawlTargetState::Inactive, Some(_)) => Err(RegistryDbError::invariant(
            "inactive crawl target must not have an effective policy",
        )),
    }
}

impl TryFrom<model::Feed> for CrawlDueInput {
    type Error = RegistryDbError;

    fn try_from(feed: model::Feed) -> RegistryDbResult<Self> {
        let feed_url = FeedUrl::try_from(feed.url).map_err(RegistryDbError::permanent)?;
        let row = feed
            .target
            .into_inner()
            .ok_or_else(|| RegistryDbError::invariant("missing active crawl target"))?;
        let state = decode_target_state(row.state, row.effective_policy)?;
        let CrawlTargetState::Active { effective_policy } = state else {
            return Err(RegistryDbError::invariant(
                "inactive target in crawl due inputs",
            ));
        };
        Ok(Self {
            feed_url,
            polling: effective_policy.polling,
            state: feed
                .crawl_state
                .into_inner()
                .map(CrawlState::try_from)
                .transpose()?,
        })
    }
}
