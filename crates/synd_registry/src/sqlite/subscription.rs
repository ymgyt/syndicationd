use synd_feed::types::FeedUrl;
use toasty::Json;

use super::{
    Transaction,
    model::{self, AsDb, FeedSubscription},
};
use crate::{
    CrawlRequestId, FeedId, RegistryDbResult, SubscriberId, Subscription, SubscriptionKey,
    crawl::policy::CrawlPolicy,
    query::{Page, PageIteratorExt, Pagination, SubscriptionCursor, SubscriptionSortKey},
    subscription::{SubscriptionRequest, SubscriptionRequestId},
};

impl Transaction<'_> {
    pub(crate) async fn find_crawl_policies(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Vec<CrawlPolicy>> {
        let policies = model::Feed::filter_by_url(model::FeedUrl::from(url))
            .subscriptions()
            .select(FeedSubscription::fields().crawl_policy())
            .exec(&mut self.inner)
            .await?;

        Ok(policies.into_iter().map(|policy| policy.0).collect())
    }

    pub(crate) async fn get_subscription(
        &mut self,
        key: &SubscriptionKey,
    ) -> RegistryDbResult<Option<Subscription>> {
        FeedSubscription::for_subscriber_and_url(&key.subscriber_id, &key.feed_url)
            .include(FeedSubscription::fields().feed())
            .first()
            .exec(&mut self.inner)
            .await?
            .map(Subscription::try_from)
            .transpose()
    }

    #[expect(
        dead_code,
        reason = "The public subscription query still uses URL cursors"
    )]
    pub(crate) async fn list_subscriptions(
        &mut self,
        subscriber: &SubscriberId,
        pagination: Pagination<SubscriptionSortKey, SubscriptionCursor>,
    ) -> RegistryDbResult<Page<Subscription, SubscriptionCursor>> {
        FeedSubscription::for_subscriber(subscriber, pagination)
            .exec(&mut self.inner)
            .await?
            .into_iter()
            .map(Subscription::try_from)
            .collect_page(pagination.first, |sub| sub.into())
    }

    pub(crate) async fn insert_subscription(
        &mut self,
        subscription: &Subscription,
    ) -> RegistryDbResult<()> {
        FeedSubscription::create()
            .subscriber_id(subscription.subscriber_id.as_str())
            .feed_id(subscription.feed_id.as_db())
            .labels(Json(subscription.labels.clone()))
            .crawl_policy(Json(subscription.crawl_policy))
            .subscribed_at(subscription.subscribed_at.to_rfc3339())
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(crate) async fn save_subscription(
        &mut self,
        subscription: &Subscription,
    ) -> RegistryDbResult<()> {
        FeedSubscription::update_by_subscriber_id_and_feed_id(
            subscription.subscriber_id.as_str(),
            subscription.feed_id.as_db(),
        )
        .labels(Json(subscription.labels.clone()))
        .crawl_policy(Json(subscription.crawl_policy))
        .exec(&mut self.inner)
        .await?;
        Ok(())
    }

    pub(crate) async fn delete_subscription(
        &mut self,
        key: &SubscriptionKey,
    ) -> RegistryDbResult<()> {
        FeedSubscription::for_subscriber_and_url(&key.subscriber_id, &key.feed_url)
            .delete()
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }
}

impl Transaction<'_> {
    pub(crate) async fn pending_subscription_request(
        &mut self,
        key: &SubscriptionKey,
    ) -> RegistryDbResult<Option<SubscriptionRequest>> {
        let fields = model::SubscriptionRequest::fields();
        model::SubscriptionRequest::filter(fields.state().is_pending())
            .filter(fields.subscriber_id().eq(key.subscriber_id.as_str()))
            .filter(fields.url().eq(model::FeedUrl::from(&key.feed_url)))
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
            .subscriber_id(request.key.subscriber_id.as_str())
            .url(model::FeedUrl::from(&request.key.feed_url))
            .attrs(Json(request.attrs.clone()))
            .requested_at(request.requested_at.timestamp_micros())
            .state(model::RequestState::Pending)
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(crate) async fn update_subscription_request(
        &mut self,
        request: &SubscriptionRequest,
    ) -> RegistryDbResult<()> {
        model::SubscriptionRequest::update_by_id(request.id.as_db())
            .attrs(Json(request.attrs.clone()))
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
            .filter(fields.url().eq(model::FeedUrl::from(url)))
            .order_by(fields.subscriber_id().asc())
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
