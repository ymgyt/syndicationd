use toasty::stmt::in_list;

use super::{
    CHUNK_SIZE, Transaction,
    model::{self, AsDb, FeedUrl},
};
use crate::{
    RegistryDbResult,
    crawl::request::{CrawlRequest, CrawlRequestId},
};

impl Transaction<'_> {
    pub(crate) async fn insert_crawl_request(
        &mut self,
        request: &CrawlRequest,
    ) -> RegistryDbResult<()> {
        model::CrawlRequest::create()
            .id(request.id.as_db())
            .url(FeedUrl::from(&request.url))
            .requested_at(request.requested_at.timestamp_micros())
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(super) async fn pending_crawl_requests(&mut self) -> RegistryDbResult<Vec<CrawlRequest>> {
        model::CrawlRequest::all()
            .exec(&mut self.inner)
            .await?
            .into_iter()
            .map(CrawlRequest::try_from)
            .collect()
    }

    pub(crate) async fn delete_crawl_requests(
        &mut self,
        ids: &[CrawlRequestId],
    ) -> RegistryDbResult<()> {
        for chunk in ids.chunks(CHUNK_SIZE) {
            let keys = chunk.iter().map(AsDb::as_db).collect::<Vec<_>>();
            model::CrawlRequest::filter(in_list(model::CrawlRequest::fields().id(), keys))
                .delete()
                .exec(&mut self.inner)
                .await?;
        }
        Ok(())
    }
}
