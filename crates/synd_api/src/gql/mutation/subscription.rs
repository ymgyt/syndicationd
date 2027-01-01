use async_graphql::{Enum, ID, InputObject, Json, Object};
use domain::{
    feed::FeedUrl,
    labels::Labels,
    subscription::{CrawlPolicy, PollingPolicy},
};
use jiff::Timestamp;
use registry::{SubscribeFeedOutput, SubscribeOutcome, UnsubscribeFeedOutput};

use crate::gql::{adaptor::Gql, error::invalid_input};

#[derive(InputObject)]
#[graphql(rename_fields = "snake_case")]
pub(super) struct SubscribeInput {
    pub(super) url: Gql<FeedUrl>,
    /// Subscription labels as a JSON object. Defaults to an empty object.
    pub(super) labels: Option<Json<Labels>>,
    /// Omit for the server default. Use {"polling":{"kind":"Never"}} or
    /// {"polling":{"kind":"Every","interval":{"secs":3600,"nanos":0}}}.
    crawl_policy: Option<Json<CrawlPolicy>>,
}

impl SubscribeInput {
    pub(super) fn crawl_policy(&self) -> async_graphql::Result<Option<CrawlPolicy>> {
        let Some(Json(policy)) = &self.crawl_policy else {
            return Ok(None);
        };
        if let PollingPolicy::Every(interval) = policy.polling
            && (interval.is_zero()
                || interval.subsec_nanos() != 0
                || i64::try_from(interval.as_secs()).is_err())
        {
            return Err(invalid_input(
                "interval must be a positive whole number of seconds",
            ));
        }
        Ok(Some(*policy))
    }
}

#[Object(name = "SubscribeOutput", rename_fields = "snake_case")]
impl Gql<SubscribeFeedOutput> {
    async fn url(&self) -> Gql<FeedUrl> {
        Gql(self.0.feed_url.clone())
    }

    async fn disposition(&self) -> SubscribeDisposition {
        match self.0.outcome {
            SubscribeOutcome::Requested { .. } => SubscribeDisposition::Requested,
            SubscribeOutcome::Unchanged => SubscribeDisposition::Unchanged,
        }
    }

    /// Present only for REQUESTED. Matches the subscription confirmation event.
    async fn request_id(&self) -> Option<ID> {
        match self.0.outcome {
            SubscribeOutcome::Requested { request_id, .. } => Some(ID(request_id.to_string())),
            SubscribeOutcome::Unchanged => None,
        }
    }

    /// Original acceptance time for a pending request. Present only for REQUESTED.
    async fn requested_at(&self) -> Option<Gql<Timestamp>> {
        match self.0.outcome {
            SubscribeOutcome::Requested { requested_at, .. } => Some(Gql(requested_at)),
            SubscribeOutcome::Unchanged => None,
        }
    }
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
enum SubscribeDisposition {
    Requested,
    Unchanged,
}

#[derive(InputObject)]
#[graphql(rename_fields = "snake_case")]
pub(super) struct UnsubscribeInput {
    pub(super) subscription_id: ID,
}

#[Object(name = "UnsubscribeOutput", rename_fields = "snake_case")]
impl Gql<UnsubscribeFeedOutput> {
    async fn subscription_id(&self) -> ID {
        ID(self.0.subscription_id.to_string())
    }

    async fn disposition(&self) -> UnsubscribeDisposition {
        UnsubscribeDisposition::Unsubscribed
    }
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
enum UnsubscribeDisposition {
    Unsubscribed,
}
