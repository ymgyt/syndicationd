use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synd_domain::{SubscriptionId, labels::Labels, subscription};
use toasty::{Deferred, Json, Model, schema::QueryMany, stmt::in_list};
use uuid::Uuid;

use super::{Feed, FeedId};
use crate::RegistryDbError;

/// An established subscription to a registered feed.
#[derive(Debug, Model)]
#[table = "feed_subscription"]
pub(crate) struct Subscription {
    #[key]
    #[column("subscription_id")]
    pub(crate) id: Uuid,
    #[unique]
    pub(crate) feed_id: FeedId,
    #[belongs_to(key = feed_id, references = id)]
    pub(crate) feed: Deferred<Feed>,
    // TODO: In the Toasty migration (#485), rename labels_json to labels and keep the JSON object.
    #[column("labels_json", type = text)]
    pub(crate) labels: Json<Labels>,
    // TODO: In #485, migrate crawl_policy_json to an embedded Manual/Interval enum.
    // Review the CHECK on polling_seconds: NULL for manual, present and positive for interval.
    #[column("crawl_policy_json", type = text)]
    pub(crate) crawl_policy: Json<CrawlPolicy>,
    pub(crate) subscribed_at: Timestamp,
}

impl Subscription {
    pub(crate) fn for_ids(ids: &[SubscriptionId]) -> QueryMany<Self> {
        let ids = ids.iter().map(SubscriptionId::as_uuid).collect::<Vec<_>>();
        Self::filter(in_list(Self::fields().id(), ids))
    }
}

impl TryFrom<Subscription> for synd_domain::Subscription {
    type Error = RegistryDbError;

    fn try_from(row: Subscription) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id.into(),
            subscribed_at: row.subscribed_at,
            labels: row.labels.0,
            crawl_policy: row.crawl_policy.0.try_into()?,
            feed_id: row.feed_id.into(),
        })
    }
}

/// JSON representation stored in feed_subscription.crawl_policy_json.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct CrawlPolicy {
    polling: PollingPolicy,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum PollingPolicy {
    Manual,
    Interval { interval_seconds: u64 },
}

impl TryFrom<CrawlPolicy> for subscription::CrawlPolicy {
    type Error = RegistryDbError;

    fn try_from(policy: CrawlPolicy) -> Result<Self, Self::Error> {
        let polling = match policy.polling {
            PollingPolicy::Manual => subscription::PollingPolicy::Never,
            PollingPolicy::Interval { interval_seconds } => {
                let interval = Duration::from_secs(interval_seconds)
                    .try_into()
                    .map_err(RegistryDbError::permanent)?;
                subscription::PollingPolicy::Every(interval)
            }
        };
        Ok(Self { polling })
    }
}
