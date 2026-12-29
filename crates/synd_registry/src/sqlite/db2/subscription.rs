use synd_feed::types::FeedUrl;
use toasty::Json;

use super::{
    Transaction,
    model::{self, AsDb, FeedSubscription, view::FeedSubscriptionView},
};
use crate::{
    RegistryDbResult, SubscriberId, Subscription, SubscriptionKey,
    crawl::target_list::{FeedSubscriptions, SubscriptionPolicy},
    subscription::SubscriptionRequest,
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
    pub(crate) async fn insert_subscription(
        &mut self,
        subscription: &Subscription,
    ) -> RegistryDbResult<()> {
        let feed_id =
            model::Feed::find_or_create_id(&mut self.inner, &subscription.feed_url).await?;
        FeedSubscription::create()
            .subscriber_id(subscription.subscriber_id.as_str())
            .feed_id(feed_id)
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
}
