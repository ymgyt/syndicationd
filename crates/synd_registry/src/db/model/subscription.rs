#![expect(
    clippy::unused_self,
    reason = "Toasty generates an unused receiver for the Every variant accessor"
)]

use std::time::Duration;

use domain::{
    SubscriptionId,
    labels::Labels,
    subscription::{self, CrawlPolicy, SubscriptionAttrs},
};
use stdx::time::Time;
use toasty::{
    Deferred, Embed, Json, Model,
    schema::QueryMany,
    stmt::{List, Query, in_list},
};
use uuid::Uuid;

use super::{AsDb, Feed, FeedId};
use crate::{
    RegistryDbError,
    db::pagination::page_by,
    query::{Pagination, Sort, SubscriptionCursor, SubscriptionSortKey},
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
    pub(crate) subscribed_at: Time,
}

impl Subscription {
    pub(crate) fn page(
        sort: Sort<SubscriptionSortKey>,
        pagination: &Pagination<SubscriptionCursor>,
        feed_ids: Option<Vec<FeedId>>,
    ) -> Query<List<Self>> {
        let SubscriptionSortKey::SubscribedAt = sort.key;
        let fields = Self::fields();
        let mut rows = Query::all();
        if let Some(ids) = feed_ids {
            rows = rows.filter(in_list(fields.feed_id(), ids));
        }
        page_by(
            rows,
            (fields.subscribed_at(), fields.id()),
            sort.direction,
            pagination,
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
                crawl_policy: CrawlPolicy::new(row.polling.try_into()?),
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

impl TryFrom<subscription::PollingPolicy> for PollingPolicy {
    type Error = RegistryDbError;

    fn try_from(policy: subscription::PollingPolicy) -> Result<Self, Self::Error> {
        match policy {
            subscription::PollingPolicy::Never => Ok(Self::Never),
            subscription::PollingPolicy::Every(interval) => {
                let interval_seconds =
                    i64::try_from(interval.as_secs()).map_err(RegistryDbError::permanent)?;
                if interval_seconds == 0 {
                    return Err(RegistryDbError::invariant(
                        "polling interval must be at least one second",
                    ));
                }
                Ok(Self::Every { interval_seconds })
            }
        }
    }
}

impl TryFrom<PollingPolicy> for subscription::PollingPolicy {
    type Error = RegistryDbError;

    fn try_from(policy: PollingPolicy) -> Result<Self, Self::Error> {
        match policy {
            PollingPolicy::Never => Ok(Self::Never),
            PollingPolicy::Every { interval_seconds } => {
                if interval_seconds <= 0 {
                    return Err(RegistryDbError::invariant(
                        "polling interval must be positive",
                    ));
                }
                Ok(Self::Every(Duration::from_secs(
                    interval_seconds.cast_unsigned(),
                )))
            }
        }
    }
}
