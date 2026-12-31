use jiff::Timestamp;
use synd_domain::{
    SubscriptionId,
    labels::Labels,
    subscription::{CrawlPolicy, SubscriptionAttrs},
};
use toasty::{
    Deferred, Json, Model,
    schema::QueryMany,
    stmt::{List, Query, in_list},
};
use uuid::Uuid;

use super::{AsDb, Feed, FeedId};
use crate::{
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
    // TODO: In the Toasty migration (#485), rename labels_json to labels and keep the JSON object.
    #[column("labels_json", type = text)]
    pub(crate) labels: Json<Labels>,
    #[column("crawl_policy_json", type = text)]
    pub(crate) crawl_policy: Json<CrawlPolicy>,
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

    pub(crate) fn for_feed_ids(ids: &[synd_domain::FeedId]) -> QueryMany<Self> {
        let ids = ids.iter().map(AsDb::as_db).collect::<Vec<_>>();
        Self::filter(in_list(Self::fields().feed_id(), ids))
    }
}

impl From<Subscription> for synd_domain::Subscription {
    fn from(row: Subscription) -> Self {
        Self {
            id: row.id.into(),
            subscribed_at: row.subscribed_at,
            attrs: SubscriptionAttrs {
                labels: row.labels.0,
                crawl_policy: row.crawl_policy.0,
            },
            feed_id: row.feed_id.into(),
        }
    }
}
