use synd_feed::types::FeedUrl;
use toasty::Json;

use super::{
    Transaction,
    model::{self, AsDb, FeedSubscription, view::FeedSubscriptionView},
};
use crate::{
    CrawlRequestId, FeedId, RegistryDbResult, SubscriberId, Subscription, SubscriptionKey,
    crawl::target_list::{FeedSubscriptions, SubscriptionPolicy},
    subscription::{SubscriptionRequest, SubscriptionRequestId},
};

impl Transaction<'_> {
    pub(crate) async fn find_feed_subscriptions(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<FeedSubscriptions> {
        type S = FeedSubscriptionView;
        let rows = S::filter(S::fields().feed_url().eq(model::FeedUrl::from(url)))
            .order_by(S::fields().subscriber_id().asc())
            .select((S::fields().subscriber_id(), S::fields().crawl_policy()))
            .exec(&mut self.inner)
            .await?;
        let subscriptions = rows
            .into_iter()
            .map(|(subscriber, policy)| {
                let key = SubscriptionKey::new(SubscriberId::new(subscriber), url.clone());
                SubscriptionPolicy::new(key, policy.0)
            })
            .collect();
        Ok(FeedSubscriptions::new(url.clone(), subscriptions))
    }

    pub(crate) async fn find_subscription(
        &mut self,
        key: &SubscriptionKey,
    ) -> RegistryDbResult<Option<Subscription>> {
        type S = FeedSubscriptionView;
        S::filter_by_subscriber_id(key.subscriber_id.as_str())
            .filter(
                S::fields()
                    .feed_url()
                    .eq(model::FeedUrl::from(&key.feed_url)),
            )
            .first()
            .exec(&mut self.inner)
            .await?
            .map(Subscription::try_from)
            .transpose()
    }

    #[cfg(test)]
    pub(crate) async fn seed_subscription(
        &mut self,
        subscription: &Subscription,
    ) -> RegistryDbResult<()> {
        let feed_id =
            model::Feed::find_or_create_id(&mut self.inner, &subscription.feed_url).await?;
        self.insert_subscription(subscription, feed_id.into()).await
    }

    pub(crate) async fn insert_subscription(
        &mut self,
        subscription: &Subscription,
        feed_id: FeedId,
    ) -> RegistryDbResult<()> {
        FeedSubscription::create()
            .subscriber_id(subscription.subscriber_id.as_str())
            .feed_id(feed_id.as_db())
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
        FeedSubscription::for_subscriber_and_url(
            &subscription.subscriber_id,
            &subscription.feed_url,
        )
        .update()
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
