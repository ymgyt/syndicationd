use synd_feed::types::{self, SubscriptionLabels};
use toasty::{Deferred, Json, Model, schema::QueryMany};

use super::{Feed, FeedPk, FeedUrl};
use crate::{SubscriberId, crawl::policy::CrawlPolicy};

/// One subscriber's terms for reading a registered feed.
#[derive(Debug, Model)]
#[table = "feed_subscription"]
#[key(subscriber_id, feed_pk)]
pub(crate) struct FeedSubscription {
    pub(crate) subscriber_id: String,
    // Toasty uses this index to resolve Feed::subscriptions by its foreign key.
    #[index]
    pub(crate) feed_pk: FeedPk,
    #[belongs_to(key = feed_pk, references = pk)]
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
