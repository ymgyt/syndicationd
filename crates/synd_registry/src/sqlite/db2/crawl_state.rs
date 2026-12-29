use std::collections::HashMap;

use synd_feed::types::FeedUrl;

use super::{
    CHUNK_SIZE, Transaction,
    model::{self, db_timestamp},
};
use crate::{RegistryDbError, RegistryDbResult, crawl::state::CrawlState};

impl Transaction<'_> {
    pub(crate) async fn find_crawl_state(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<CrawlState>> {
        model::CrawlState::filter_by_url(model::FeedUrl::from(url))
            .first()
            .exec(&mut self.inner)
            .await?
            .map(CrawlState::try_from)
            .transpose()
    }

    pub(crate) async fn find_crawl_states(
        &mut self,
        urls: &[&FeedUrl],
    ) -> RegistryDbResult<HashMap<FeedUrl, CrawlState>> {
        let mut states = HashMap::with_capacity(urls.len());
        for chunk in urls.chunks(CHUNK_SIZE) {
            let urls = chunk.iter().copied().map(model::FeedUrl::from).collect();
            let rows = model::CrawlState::for_urls(urls)
                .exec(&mut self.inner)
                .await?;
            for row in rows {
                let state = CrawlState::try_from(row)?;
                states.insert(state.feed_url.clone(), state);
            }
        }
        Ok(states)
    }

    pub(crate) async fn save_crawl_state(&mut self, state: CrawlState) -> RegistryDbResult<()> {
        let last = &state.last;
        model::CrawlState::upsert_by_url(model::FeedUrl::from(&state.feed_url))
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
