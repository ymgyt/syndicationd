#![expect(
    clippy::unused_self,
    reason = "Toasty generates an unused receiver for the Every variant accessor"
)]

use domain::{
    SubscriptionId,
    labels::Labels,
    subscription::{self, CrawlPolicy, PollingInterval, SubscriptionAttrs},
};
use jiff::Timestamp;
use toasty::{
    Deferred, Embed, Json, Model,
    schema::QueryMany,
    stmt::{List, Query, in_list},
};
use uuid::Uuid;

use super::{AsDb, Feed, FeedId};
use crate::{
    RegistryDbError,
    query::{SubscriptionSortKey, SubscriptionsQuery},
    sqlite::pagination::page_by,
};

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
    #[column(type = text)]
    pub(crate) labels: Json<Labels>,
    pub(crate) polling: PollingPolicy,
    pub(crate) subscribed_at: Timestamp,
}

impl Subscription {
    pub(crate) fn page(query: &SubscriptionsQuery) -> Query<List<Self>> {
        let SubscriptionSortKey::SubscribedAt = query.sort.key;
        let fields = Self::fields();
        page_by(
            Query::all(),
            (fields.subscribed_at(), fields.id()),
            query.sort.direction,
            &query.pagination,
            |cursor| (cursor.subscribed_at, cursor.subscription_id.as_uuid()),
        )
    }

    pub(crate) fn for_ids(ids: &[SubscriptionId]) -> QueryMany<Self> {
        let ids = ids.iter().map(SubscriptionId::as_uuid).collect::<Vec<_>>();
        Self::filter(in_list(Self::fields().id(), ids))
    }

    pub(crate) fn for_feed_ids(ids: &[domain::FeedId]) -> QueryMany<Self> {
        let ids = ids.iter().map(AsDb::as_db).collect::<Vec<_>>();
        Self::filter(in_list(Self::fields().feed_id(), ids))
    }
}

impl TryFrom<Subscription> for domain::Subscription {
    type Error = RegistryDbError;

    fn try_from(row: Subscription) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id.into(),
            subscribed_at: row.subscribed_at,
            attrs: SubscriptionAttrs {
                labels: row.labels.0,
                crawl_policy: row.polling.try_into()?,
            },
            feed_id: row.feed_id.into(),
        })
    }
}

/// Polling settings shared by pending requests, subscriptions and crawl targets.
#[derive(Debug, Clone, Copy, Embed)]
#[column(type = text)]
pub(crate) enum PollingPolicy {
    Never,
    Every { interval_seconds: i64 },
}

impl From<CrawlPolicy> for PollingPolicy {
    fn from(policy: CrawlPolicy) -> Self {
        match policy.polling {
            subscription::PollingPolicy::Never => Self::Never,
            subscription::PollingPolicy::Every(interval) => Self::Every {
                interval_seconds: interval.seconds(),
            },
        }
    }
}

impl TryFrom<PollingPolicy> for CrawlPolicy {
    type Error = RegistryDbError;

    fn try_from(policy: PollingPolicy) -> Result<Self, Self::Error> {
        let polling = match policy {
            PollingPolicy::Never => subscription::PollingPolicy::Never,
            PollingPolicy::Every { interval_seconds } => subscription::PollingPolicy::Every(
                PollingInterval::try_from(interval_seconds).map_err(RegistryDbError::permanent)?,
            ),
        };
        Ok(Self { polling })
    }
}
