use domain::{SubscriptionId, feed::FeedUrl};
use toasty::Json;

use super::{
    Transaction,
    model::{self, AsDb},
};
use crate::{
    CrawlRequestId, FeedId, FeedRegistryError, RegistryDbResult,
    subscription::{SubscriptionReject, SubscriptionRequest, SubscriptionRequestId},
};

impl Transaction<'_> {
    pub(crate) async fn find_subscription_by_feed_url(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<domain::Subscription>> {
        let fields = model::Subscription::fields();
        model::Subscription::filter(fields.feed().url().eq(url.as_str()))
            .first()
            .exec(&mut self.inner)
            .await?
            .map(domain::Subscription::try_from)
            .transpose()
    }

    pub(crate) async fn insert_subscription(
        &mut self,
        subscription: &domain::Subscription,
    ) -> RegistryDbResult<()> {
        model::Subscription::create()
            .id(subscription.id.as_uuid())
            .feed_id(subscription.feed_id.as_db())
            .labels(Json(subscription.attrs.labels.clone()))
            .polling(model::PollingPolicy::try_from(
                subscription.attrs.crawl_policy.polling,
            )?)
            .subscribed_at(subscription.subscribed_at)
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(crate) async fn delete_subscription(
        &mut self,
        id: SubscriptionId,
    ) -> Result<FeedId, FeedRegistryError> {
        let feed_id = model::Subscription::filter_by_id(id.as_uuid())
            .select(model::Subscription::fields().feed_id())
            .first()
            .exec(&mut self.inner)
            .await?
            .ok_or(SubscriptionReject::NotSubscribed(id))?;
        model::Subscription::filter_by_id(id.as_uuid())
            .delete()
            .exec(&mut self.inner)
            .await?;
        Ok(feed_id.into())
    }
}

impl Transaction<'_> {
    pub(crate) async fn pending_subscription_request(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<SubscriptionRequest>> {
        let fields = model::SubscriptionRequest::fields();
        model::SubscriptionRequest::filter(fields.state().is_pending())
            .filter(fields.url().eq(url.as_str()))
            .first()
            .exec(&mut self.inner)
            .await?
            .map(SubscriptionRequest::try_from)
            .transpose()
    }

    pub(crate) async fn insert_subscription_request(
        &mut self,
        request: &SubscriptionRequest,
    ) -> RegistryDbResult<()> {
        model::SubscriptionRequest::create()
            .id(request.id.as_db())
            .url(request.feed_url.as_str())
            .labels(Json(request.attrs.labels.clone()))
            .polling(model::PollingPolicy::try_from(
                request.attrs.crawl_policy.polling,
            )?)
            .requested_at(request.requested_at)
            .state(model::RequestState::Pending)
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(crate) async fn pending_request_by_id(
        &mut self,
        id: SubscriptionRequestId,
    ) -> RegistryDbResult<Option<SubscriptionRequest>> {
        model::SubscriptionRequest::filter_by_id(id.as_db())
            .filter(model::SubscriptionRequest::fields().state().is_pending())
            .first()
            .exec(&mut self.inner)
            .await?
            .map(SubscriptionRequest::try_from)
            .transpose()
    }

    pub(crate) async fn pending_requests_for_url(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Vec<SubscriptionRequest>> {
        let fields = model::SubscriptionRequest::fields();
        model::SubscriptionRequest::filter(fields.state().is_pending())
            .filter(fields.url().eq(url.as_str()))
            .exec(&mut self.inner)
            .await?
            .into_iter()
            .map(SubscriptionRequest::try_from)
            .collect()
    }

    pub(crate) async fn fulfill_subscription_request(
        &mut self,
        id: SubscriptionRequestId,
        feed_id: FeedId,
    ) -> RegistryDbResult<()> {
        model::SubscriptionRequest::update_by_id(id.as_db())
            .state(model::RequestState::Succeeded)
            .feed_id(feed_id.as_db())
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(crate) async fn record_subscription_crawl(
        &mut self,
        request_id: SubscriptionRequestId,
        crawl_id: CrawlRequestId,
    ) -> RegistryDbResult<()> {
        model::SubscriptionRequestCrawl::create()
            .subscription_request_id(request_id.as_db())
            .crawl_request_id(crawl_id.as_db())
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }
}
