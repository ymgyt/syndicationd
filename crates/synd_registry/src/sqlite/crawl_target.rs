use synd_feed::types::FeedUrl;
use toasty::Json;

use super::{Transaction, model};
use crate::{
    RegistryDbError, RegistryDbResult,
    crawl::{
        policy::CrawlPolicy,
        target_list::{self, CrawlTargetState},
    },
};

impl Transaction<'_> {
    pub(crate) async fn active_crawl_targets(
        &mut self,
    ) -> RegistryDbResult<Vec<target_list::CrawlTarget>> {
        // Toasty's cursor misses rows when ordered by the related feed URL.
        // Page by the target key, then restore URL order for equal due times.
        let fields = model::CrawlTarget::fields();
        let mut page = model::CrawlTarget::filter(fields.state().is_active())
            .include(fields.feed())
            .order_by(fields.feed_id().asc())
            .paginate(1_000)
            .exec(&mut self.inner)
            .await?;

        let mut targets = Vec::new();
        loop {
            for row in page.items.drain(..) {
                targets.push(target_list::CrawlTarget::try_from(row)?);
            }
            let Some(next) = page.next(&mut self.inner).await? else {
                break;
            };
            page = next;
        }
        targets.sort_unstable_by(|a, b| a.feed_url.cmp(&b.feed_url));
        Ok(targets)
    }

    pub(crate) async fn find_crawl_target(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<target_list::CrawlTarget>> {
        let fields = model::CrawlTarget::fields();
        model::CrawlTarget::filter(fields.feed().url().eq(model::FeedUrl::from(url)))
            .include(fields.feed())
            .first()
            .exec(&mut self.inner)
            .await?
            .map(target_list::CrawlTarget::try_from)
            .transpose()
    }

    pub(crate) async fn save_crawl_target_state(
        &mut self,
        url: &FeedUrl,
        state: &CrawlTargetState,
    ) -> RegistryDbResult<()> {
        let feed_id = model::Feed::filter_by_url(model::FeedUrl::from(url))
            .select(model::Feed::fields().id())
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
        model::CrawlTarget::upsert_by_feed_id(feed_id)
            .state(state)
            .effective_policy(policy)
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }
}

impl TryFrom<model::CrawlTarget> for target_list::CrawlTarget {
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
