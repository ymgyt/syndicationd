use domain::{FeedId, feed::FeedUrl, subscription::CrawlPolicy};
use toasty::stmt::IntoExpr;

use super::{
    Transaction,
    model::{self, AsDb},
};
use crate::{
    RegistryDbError, RegistryDbResult,
    crawl::target_list::{self, CrawlTargetState},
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

    pub(crate) async fn crawl_target_inputs(
        &mut self,
        feed_id: FeedId,
    ) -> RegistryDbResult<(FeedUrl, Option<CrawlTargetState>, Option<CrawlPolicy>)> {
        // Both relations are optional: the target may not exist yet and the
        // subscription may already have been removed.
        let fields = model::Feed::fields();
        let (url, state, effective_policy, polling) = model::Feed::filter_by_id(feed_id.as_db())
            .select((
                fields.url(),
                fields
                    .target()
                    .state()
                    .into_expr()
                    .cast::<Option<model::CrawlTargetState>>(),
                fields.target().effective_policy(),
                fields
                    .subscription()
                    .polling()
                    .into_expr()
                    .cast::<Option<model::PollingPolicy>>(),
            ))
            .one()
            .exec(&mut self.inner)
            .await?;
        let url = FeedUrl::parse(&url).map_err(RegistryDbError::permanent)?;
        let previous = state
            .map(|state| decode_target_state(state, effective_policy))
            .transpose()?;
        let policy = match polling {
            Some(polling) => Some(CrawlPolicy::new(polling.try_into()?)),
            None => None,
        };
        Ok((url, previous, policy))
    }

    pub(crate) async fn save_crawl_target_state(
        &mut self,
        feed_id: FeedId,
        state: &CrawlTargetState,
    ) -> RegistryDbResult<()> {
        let (state, policy) = match state {
            CrawlTargetState::Active { effective_policy } => (
                model::CrawlTargetState::Active,
                Some(model::PollingPolicy::try_from(effective_policy.polling)?),
            ),
            CrawlTargetState::Inactive => (model::CrawlTargetState::Inactive, None),
        };
        model::CrawlTarget::upsert_by_feed_id(feed_id.as_db())
            .state(state)
            .effective_policy(policy)
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }
}

type CrawlTargetRow = (
    String,
    model::CrawlTargetState,
    Option<model::PollingPolicy>,
);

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
    policy: Option<model::PollingPolicy>,
) -> RegistryDbResult<CrawlTargetState> {
    match (state, policy) {
        (model::CrawlTargetState::Active, Some(polling)) => Ok(CrawlTargetState::Active {
            effective_policy: CrawlPolicy::new(polling.try_into()?),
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
