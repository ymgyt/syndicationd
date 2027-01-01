use async_graphql::{Enum, ID, InputObject, Json, Object};
use domain::{
    feed::FeedUrl,
    labels::Labels,
    subscription::{CrawlPolicy, PollingInterval, PollingPolicy},
};
use feed::types::Time;
use registry::{SubscribeFeedOutput, SubscribeOutcome, UnsubscribeFeedOutput};

use super::ResponseStatus;
use crate::gql::{adaptor::Gql, error::invalid_input};

#[derive(InputObject)]
pub(super) struct SubscribeInput {
    pub(super) url: Gql<FeedUrl>,
    /// Subscription labels as a JSON object. Defaults to an empty object.
    pub(super) labels: Option<Json<Labels>>,
    pub(super) crawl_policy: Option<CrawlPolicyInput>,
}

#[derive(InputObject)]
pub(super) struct CrawlPolicyInput {
    polling: PollingPolicyInput,
}

impl CrawlPolicyInput {
    pub(super) fn into_policy(self) -> async_graphql::Result<CrawlPolicy> {
        Ok(CrawlPolicy {
            polling: self.polling.into_policy()?,
        })
    }
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
enum PollingPolicyKindInput {
    Manual,
    Interval,
}

#[derive(InputObject)]
struct PollingPolicyInput {
    kind: PollingPolicyKindInput,
    interval_seconds: Option<i64>,
}

impl PollingPolicyInput {
    fn into_policy(self) -> async_graphql::Result<PollingPolicy> {
        match self.kind {
            PollingPolicyKindInput::Manual => {
                if self.interval_seconds.is_some() {
                    return Err(invalid_input(
                        "intervalSeconds must be omitted when polling policy kind is MANUAL",
                    ));
                }
                Ok(PollingPolicy::Never)
            }
            PollingPolicyKindInput::Interval => {
                let seconds = self.interval_seconds.ok_or_else(|| {
                    invalid_input(
                        "intervalSeconds is required when polling policy kind is INTERVAL",
                    )
                })?;
                PollingInterval::try_from(seconds)
                    .map(PollingPolicy::Every)
                    .map_err(|_| invalid_input("intervalSeconds must be a positive integer"))
            }
        }
    }
}

#[Object(name = "SubscribeOutput")]
impl Gql<SubscribeFeedOutput> {
    async fn status(&self) -> ResponseStatus {
        ResponseStatus::ok()
    }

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
    async fn requested_at(&self) -> Option<Gql<Time>> {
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
pub(super) struct UnsubscribeInput {
    pub(super) subscription_id: ID,
}

#[Object(name = "UnsubscribeOutput")]
impl Gql<UnsubscribeFeedOutput> {
    async fn status(&self) -> ResponseStatus {
        ResponseStatus::ok()
    }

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
