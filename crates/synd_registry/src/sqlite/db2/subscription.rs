use synd_feed::types::FeedUrl;
use toasty::Json;

use super::{
    Transaction,
    model::{self, FeedSubscription, view::FeedSubscriptionView},
};
use crate::{
    RegistryDbResult, SubscriberId, Subscription, SubscriptionKey,
    crawl::target_list::{FeedSubscriptions, SubscriptionPolicy},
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

    pub(crate) async fn insert_subscription(
        &mut self,
        subscription: &Subscription,
    ) -> RegistryDbResult<()> {
        let feed_pk =
            model::Feed::find_or_create_pk(&mut self.inner, &subscription.feed_url).await?;
        FeedSubscription::create()
            .subscriber_id(subscription.subscriber_id.as_str())
            .feed_pk(feed_pk)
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
