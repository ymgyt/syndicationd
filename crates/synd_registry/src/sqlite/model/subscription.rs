use synd_feed::types::{self, SubscriptionLabels};
use toasty::{Deferred, Json, Model, schema::QueryMany};

use super::{Feed, FeedId, FeedUrl};
use crate::{RegistryDbError, SubscriberId, Subscription, crawl::policy::CrawlPolicy};

/// One subscriber's terms for reading a registered feed.
#[derive(Debug, Model)]
#[table = "feed_subscription"]
#[key(subscriber_id, feed_id)]
pub(crate) struct FeedSubscription {
    pub(crate) subscriber_id: String,
    // Toasty uses this index to resolve Feed::subscriptions by its foreign key.
    #[index]
    pub(crate) feed_id: FeedId,
    #[belongs_to(key = feed_id, references = id)]
    pub(crate) feed: Deferred<Feed>,
    // TODO: In the Toasty migration (#485), rename labels_json to labels and keep the JSON object.
    #[column("labels_json", type = text)]
    pub(crate) labels: Json<SubscriptionLabels>,
    // TODO: In #485, migrate crawl_policy_json to an embedded Manual/Interval enum.
    // Review the CHECK on polling_seconds: NULL for manual, present and positive for interval.
    #[column("crawl_policy_json", type = text)]
    pub(crate) crawl_policy: Json<CrawlPolicy>,
    /// The timestamp stored as text by the existing SQLite writer.
    pub(crate) subscribed_at: String,
}

impl FeedSubscription {
    pub(crate) fn for_subscriber_and_url(
        subscriber: &SubscriberId,
        url: &types::FeedUrl,
    ) -> QueryMany<Self> {
        Feed::filter_by_url(FeedUrl::from(url))
            .subscriptions()
            .filter(Self::fields().subscriber_id().eq(subscriber.as_str()))
    }
}

impl TryFrom<FeedSubscription> for Subscription {
    type Error = RegistryDbError;

    fn try_from(row: FeedSubscription) -> Result<Self, Self::Error> {
        if row.feed.is_unloaded() {
            return Err(RegistryDbError::invariant(
                "subscription feed was not loaded",
            ));
        }
        Ok(Self {
            subscriber_id: SubscriberId::new(row.subscriber_id),
            feed_id: row.feed_id.into(),
            feed_url: row
                .feed
                .into_inner()
                .url
                .try_into()
                .map_err(RegistryDbError::permanent)?,
            labels: row.labels.0,
            crawl_policy: row.crawl_policy.0,
            subscribed_at: row
                .subscribed_at
                .parse()
                .map_err(RegistryDbError::permanent)?,
        })
    }
}
