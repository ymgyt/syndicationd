use synd_feed::types::FeedUrl;

use super::{
    Transaction,
    model::{self, db_timestamp},
};
use crate::{RegistryDbError, RegistryDbResult, crawl::state::CrawlState};

impl Transaction<'_> {
    pub(crate) async fn find_crawl_state(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<CrawlState>> {
        let fields = model::CrawlState::fields();
        model::CrawlState::filter(fields.feed().url().eq(model::FeedUrl::from(url)))
            .include(fields.feed())
            .first()
            .exec(&mut self.inner)
            .await?
            .map(CrawlState::try_from)
            .transpose()
    }

    pub(crate) async fn save_crawl_state(&mut self, state: CrawlState) -> RegistryDbResult<()> {
        let feed_pk = model::Feed::filter_by_url(model::FeedUrl::from(&state.feed_url))
            .select(model::Feed::fields().pk())
            .one()
            .exec(&mut self.inner)
            .await?;
        let last = &state.last;
        model::CrawlState::upsert_by_feed_pk(feed_pk)
            .last_started_at(db_timestamp(last.started_at)?)
            .last_finished_at(db_timestamp(last.finished_at)?)
            .last_http_status(last.http_status.map(|status| i64::from(status.as_u16())))
            .last_error_kind(last.error.map(|error| error.kind.to_string()))
            .failure_streak(
                i64::try_from(state.health.failure_streak.value())
                    .map_err(RegistryDbError::permanent)?,
            )
            .retry_after(last.retry_after.map(db_timestamp).transpose()?)
            .etag(state.conditional.etag)
            .last_modified(state.conditional.last_modified)
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }
}
