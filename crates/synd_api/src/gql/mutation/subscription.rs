use async_graphql::{Enum, Error, InputObject, Json, Object};
use synd_domain::{
    labels::Labels,
    subscription::{CrawlPolicy, PollingInterval, PollingPolicy},
};
use synd_feed::types::{FeedUrl, Time};
use synd_registry::{
    SubscribeFeedOutput, SubscribeOutcome, UnsubscribeFeedOutput, UnsubscribeOutcome,
};

use super::ResponseStatus;
use crate::gql::adaptor::Gql;

#[derive(InputObject)]
pub(super) struct SubscribeInput {
    pub(super) url: FeedUrl,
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
                    return Err(Error::new(
                        "intervalSeconds must be omitted when polling policy kind is MANUAL",
                    ));
                }
                Ok(PollingPolicy::Never)
            }
            PollingPolicyKindInput::Interval => {
                let seconds = self.interval_seconds.ok_or_else(|| {
                    Error::new("intervalSeconds is required when polling policy kind is INTERVAL")
                })?;
                let seconds = u64::try_from(seconds)
                    .map_err(|_| Error::new("intervalSeconds must be a positive integer"))?;
                if seconds == 0 {
                    return Err(Error::new("intervalSeconds must be greater than zero"));
                }
                let interval = PollingInterval::try_from(std::time::Duration::from_secs(seconds))
                    .map_err(|err| Error::new(err.to_string()))?;
                Ok(PollingPolicy::Every(interval))
            }
        }
    }
}

#[Object(name = "SubscribeOutput")]
impl Gql<SubscribeFeedOutput> {
    async fn status(&self) -> ResponseStatus {
        ResponseStatus::ok()
    }

    async fn url(&self) -> FeedUrl {
        self.0.feed_url.clone().into()
    }

    async fn disposition(&self) -> SubscribeDisposition {
        match self.0.outcome {
            SubscribeOutcome::Requested { .. } => SubscribeDisposition::Requested,
            SubscribeOutcome::Changed => SubscribeDisposition::Changed,
            SubscribeOutcome::Unchanged => SubscribeDisposition::Unchanged,
        }
    }

    /// Original acceptance time for a pending request. Present only for REQUESTED.
    async fn requested_at(&self) -> Option<Gql<Time>> {
        match self.0.outcome {
            SubscribeOutcome::Requested { requested_at } => Some(Gql(requested_at)),
            SubscribeOutcome::Changed | SubscribeOutcome::Unchanged => None,
        }
    }
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
enum SubscribeDisposition {
    Requested,
    Changed,
    Unchanged,
}

#[derive(InputObject)]
pub(super) struct UnsubscribeInput {
    pub(super) url: FeedUrl,
}

#[Object(name = "UnsubscribeOutput")]
impl Gql<UnsubscribeFeedOutput> {
    async fn status(&self) -> ResponseStatus {
        ResponseStatus::ok()
    }

    async fn url(&self) -> &FeedUrl {
        &self.0.subscription().feed_url
    }

    async fn disposition(&self) -> UnsubscribeDisposition {
        match self.0.outcome {
            UnsubscribeOutcome::Unsubscribed(_) => UnsubscribeDisposition::Unsubscribed,
        }
    }
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
enum UnsubscribeDisposition {
    Unsubscribed,
}
