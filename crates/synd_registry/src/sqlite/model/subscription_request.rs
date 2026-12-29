use chrono::DateTime;
use toasty::{Embed, Json, Model};
use uuid::Uuid;

use super::{AsDb, FeedId, FeedUrl, crawl_request::CrawlRequestId};
use crate::{FeedSubscriptionAttrs, RegistryDbError, SubscriberId, SubscriptionKey, subscription};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
pub(crate) struct SubscriptionRequestId(Uuid);

impl From<SubscriptionRequestId> for subscription::SubscriptionRequestId {
    fn from(id: SubscriptionRequestId) -> Self {
        id.0.into()
    }
}

impl AsDb for subscription::SubscriptionRequestId {
    type Db = SubscriptionRequestId;

    fn as_db(&self) -> Self::Db {
        SubscriptionRequestId(self.as_uuid())
    }
}

#[derive(Debug, Clone, Copy, Embed)]
#[column(type = text)]
pub(crate) enum RequestState {
    Pending,
    Succeeded,
    Cancelled,
}

/// The request keeps its identity when its terms change before fulfillment.
#[derive(Debug, Model)]
#[table = "subscription_request"]
pub(crate) struct SubscriptionRequest {
    #[key]
    id: SubscriptionRequestId,
    subscriber_id: String,
    url: FeedUrl,
    #[column("attrs_json", type = text)]
    attrs: Json<FeedSubscriptionAttrs>,
    requested_at: i64,
    state: RequestState,
    feed_id: Option<FeedId>,
}

impl TryFrom<SubscriptionRequest> for subscription::SubscriptionRequest {
    type Error = RegistryDbError;

    fn try_from(row: SubscriptionRequest) -> Result<Self, Self::Error> {
        if !matches!(row.state, RequestState::Pending) {
            return Err(RegistryDbError::invariant(
                "expected pending subscription request",
            ));
        }
        Ok(Self {
            id: row.id.into(),
            key: SubscriptionKey::new(
                SubscriberId::new(row.subscriber_id),
                row.url.try_into().map_err(RegistryDbError::permanent)?,
            ),
            attrs: row.attrs.0,
            requested_at: DateTime::from_timestamp_micros(row.requested_at).ok_or_else(|| {
                RegistryDbError::invariant("invalid subscription request timestamp")
            })?,
        })
    }
}

/// Links a subscription request to a crawl even after that crawl completes.
#[derive(Debug, Model)]
#[table = "subscription_request_crawl"]
#[key(subscription_request_id, crawl_request_id)]
pub(crate) struct SubscriptionRequestCrawl {
    subscription_request_id: SubscriptionRequestId,
    crawl_request_id: CrawlRequestId,
}
