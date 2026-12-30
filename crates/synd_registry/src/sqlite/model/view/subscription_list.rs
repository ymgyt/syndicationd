use synd_feed::types::SubscriptionLabels;
use toasty::{Json, Model};

use super::super::{FeedId, FeedUrl};
use crate::{RegistryDbError, SubscriberId, crawl::policy::CrawlPolicy};

/// One subscription and its feed URL, read from the SQLite view.
// TODO: Keep the view DDL from migration 0010 when switching migration generators (#485).
// Toasty generates a table and index for this model.
#[derive(Debug, Model)]
#[table = "subscription_list"]
#[key(subscriber_id, feed_id)]
pub(crate) struct FeedSubscriptionView {
    #[index]
    subscriber_id: String,
    feed_id: FeedId,
    feed_url: FeedUrl,
    #[column(type = text)]
    labels: Json<SubscriptionLabels>,
    #[column(type = text)]
    crawl_policy: Json<CrawlPolicy>,
    subscribed_at: String,
}

impl TryFrom<FeedSubscriptionView> for crate::Subscription {
    type Error = RegistryDbError;

    fn try_from(subscription: FeedSubscriptionView) -> Result<Self, Self::Error> {
        Ok(Self {
            subscriber_id: SubscriberId::new(subscription.subscriber_id),
            feed_id: subscription.feed_id.into(),
            feed_url: subscription
                .feed_url
                .try_into()
                .map_err(RegistryDbError::permanent)?,
            labels: subscription.labels.0,
            crawl_policy: subscription.crawl_policy.0,
            subscribed_at: subscription
                .subscribed_at
                .parse()
                .map_err(RegistryDbError::permanent)?,
        })
    }
}
