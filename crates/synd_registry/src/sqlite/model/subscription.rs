use jiff::Timestamp;
use synd_domain::{
    SubscriptionId,
    labels::Labels,
    subscription::{CrawlPolicy, SubscriptionAttrs},
};
use toasty::{Deferred, Json, Model, schema::QueryMany, stmt::in_list};
use uuid::Uuid;

use super::{Feed, FeedId};
use crate::{
    query::{SortDirection, SubscriptionSortKey, SubscriptionsQuery},
    sqlite::pagination::PageSizeExt,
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
    pub(crate) fn page(query: &SubscriptionsQuery) -> QueryMany<Self> {
        let SubscriptionSortKey::SubscribedAt = query.sort.key;
        let fields = Self::fields();
        let mut rows = Self::all();
        if let Some(cursor) = &query.pagination.after {
            let time = cursor.subscribed_at;
            let id = cursor.subscription_id.as_uuid();
            // Keep the time range explicit so SQLite can seek into the index.
            let different_time = fields.subscribed_at().ne(time);
            rows = rows.filter(match query.sort.direction {
                SortDirection::Asc => fields
                    .subscribed_at()
                    .ge(time)
                    .and(different_time.or(fields.id().gt(id))),
                SortDirection::Desc => fields
                    .subscribed_at()
                    .le(time)
                    .and(different_time.or(fields.id().lt(id))),
            });
        }
        match query.sort.direction {
            SortDirection::Asc => rows
                .order_by(fields.subscribed_at().asc())
                .order_by(fields.id().asc()),
            SortDirection::Desc => rows
                .order_by(fields.subscribed_at().desc())
                .order_by(fields.id().desc()),
        }
        .limit(query.pagination.first.get().with_lookahead())
    }

    pub(crate) fn for_ids(ids: &[SubscriptionId]) -> QueryMany<Self> {
        let ids = ids.iter().map(SubscriptionId::as_uuid).collect::<Vec<_>>();
        Self::filter(in_list(Self::fields().id(), ids))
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
