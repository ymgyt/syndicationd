use chrono::{DateTime, Utc};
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
    pub(crate) async fn find_crawl_target(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<CrawlTarget>> {
        let fields = model::CrawlTarget::fields();
        let row = model::Feed::filter_by_url(model::FeedUrl::from(url))
            .target()
            .select((
                fields.feed().url(),
                fields.state(),
                fields.effective_policy(),
                fields.manual_requested_at(),
            ))
            .first()
            .exec(&mut self.inner)
            .await?;
        let Some((feed_url, state, policy, requested_at)) = row else {
            return Ok(None);
        };

        Ok(Some(CrawlTarget {
            feed_url: FeedUrl::try_from(feed_url).map_err(RegistryDbError::permanent)?,
            state: decode_target_state(state, policy)?,
            manual_requested_at: decode_requested_at(requested_at.as_deref())?,
        }))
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
        // Only the request and completion handlers write manual_requested_at.
        model::CrawlTarget::upsert_by_feed_pk(feed_pk)
            .state(state)
            .effective_policy(policy)
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(crate) async fn save_manual_request(
        &mut self,
        target: &CrawlTarget,
    ) -> RegistryDbResult<()> {
        model::Feed::filter_by_url(model::FeedUrl::from(&target.feed_url))
            .target()
            .update()
            .manual_requested_at(target.manual_requested_at.map(|at| at.to_rfc3339()))
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(crate) async fn clear_manual_request(
        &mut self,
        url: &FeedUrl,
        started_at: DateTime<Utc>,
    ) -> RegistryDbResult<()> {
        model::Feed::filter_by_url(model::FeedUrl::from(url))
            .target()
            .filter(
                model::CrawlTarget::fields()
                    .manual_requested_at()
                    .le(started_at.to_rfc3339()),
            )
            .update()
            .manual_requested_at(None::<String>)
            .exec(&mut self.inner)
            .await?;
        Ok(())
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

fn decode_requested_at(value: Option<&str>) -> RegistryDbResult<Option<DateTime<Utc>>> {
    value
        .map(str::parse)
        .transpose()
        .map_err(RegistryDbError::permanent)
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
            manual_requested_at: decode_requested_at(row.manual_requested_at.as_deref())?,
            state: feed
                .crawl_state
                .into_inner()
                .map(CrawlState::try_from)
                .transpose()?,
        })
    }
}
