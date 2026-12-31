use synd_domain::feed::FeedUrl;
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
        let fields = model::CrawlTarget::fields();
        let mut targets = model::CrawlTarget::filter(fields.state().is_active())
            .select((
                fields.feed().url(),
                fields.state(),
                fields.effective_policy(),
            ))
            .exec(&mut self.inner)
            .await?
            .into_iter()
            .map(target_list::CrawlTarget::try_from)
            .collect::<RegistryDbResult<Vec<_>>>()?;
        // Preserve URL order for equal due times.
        targets.sort_unstable_by(|a, b| a.feed_url.cmp(&b.feed_url));
        Ok(targets)
    }

    pub(crate) async fn find_crawl_target(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<target_list::CrawlTarget>> {
        let fields = model::CrawlTarget::fields();
        model::CrawlTarget::filter(fields.feed().url().eq(url.as_str()))
            .select((
                fields.feed().url(),
                fields.state(),
                fields.effective_policy(),
            ))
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
        let feed_id = model::Feed::filter_by_url(url.as_str())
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

type CrawlTargetRow = (String, model::CrawlTargetState, Option<Json<CrawlPolicy>>);

impl TryFrom<CrawlTargetRow> for target_list::CrawlTarget {
    type Error = RegistryDbError;

    fn try_from((url, state, policy): CrawlTargetRow) -> RegistryDbResult<Self> {
        Ok(Self {
            feed_url: FeedUrl::parse(&url).map_err(RegistryDbError::permanent)?,
            state: decode_target_state(state, policy)?,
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
