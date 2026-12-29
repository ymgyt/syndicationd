use async_graphql::{Context, Enum, Error, ID, InputObject, Json, Object, SimpleObject};
use synd_feed::types::{FeedUrl, SubscriptionLabels, TimelineName};
use synd_registry::{
    CreateTimelineCommand, SubscribeFeedCommand, SubscribeFeedOutput, SubscribeOutcome,
    UnsubscribeFeedCommand, UnsubscribeOutcome,
    crawl::policy::{CrawlPolicy, PollingInterval, PollingPolicy},
    timeline::CelText,
};

use crate::gql::{registry, scalar::Rfc3339Time, subscriber_id};

#[derive(Enum, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ResponseCode {
    Ok,
    Unauthorized,
    InvalidFeedUrl,
    FeedUnavailable,
    InternalError,
}

#[derive(SimpleObject, Clone, PartialEq, Eq, Debug)]
pub(crate) struct ResponseStatus {
    code: ResponseCode,
}

impl ResponseStatus {
    pub(crate) fn ok() -> Self {
        ResponseStatus {
            code: ResponseCode::Ok,
        }
    }
}

#[derive(InputObject)]
struct SubscribeFeedInput {
    url: FeedUrl,
    /// Subscription labels as a JSON object. Defaults to an empty object.
    labels: Option<Json<SubscriptionLabels>>,
    crawl_policy: Option<CrawlPolicyInput>,
}

#[derive(InputObject)]
struct CrawlPolicyInput {
    polling: PollingPolicyInput,
}

impl CrawlPolicyInput {
    fn into_policy(self) -> async_graphql::Result<CrawlPolicy> {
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
                Ok(PollingPolicy::manual())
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
                Ok(PollingPolicy::interval(interval))
            }
        }
    }
}

#[derive(SimpleObject)]
struct SubscribeFeedPayload {
    status: ResponseStatus,
    url: FeedUrl,
    disposition: SubscribeDisposition,
    /// Original acceptance time for a pending request. Present only for REQUESTED.
    requested_at: Option<Rfc3339Time>,
}

impl From<SubscribeFeedOutput> for SubscribeFeedPayload {
    fn from(output: SubscribeFeedOutput) -> Self {
        let (disposition, requested_at) = match output.outcome {
            SubscribeOutcome::Requested { requested_at } => {
                (SubscribeDisposition::Requested, Some(requested_at.into()))
            }
            SubscribeOutcome::Changed => (SubscribeDisposition::Changed, None),
            SubscribeOutcome::Unchanged => (SubscribeDisposition::Unchanged, None),
        };
        Self {
            status: ResponseStatus::ok(),
            url: output.subscription.feed_url,
            disposition,
            requested_at,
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
struct UnsubscribeFeedInput {
    url: FeedUrl,
}

#[derive(SimpleObject)]
struct UnsubscribeFeedPayload {
    status: ResponseStatus,
    url: FeedUrl,
    disposition: UnsubscribeDisposition,
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
enum UnsubscribeDisposition {
    Unsubscribed,
}

#[derive(InputObject)]
struct CreateTimelineInput {
    name: TimelineName,
    filter_expression: CelText,
}

#[derive(SimpleObject)]
struct CreateTimelinePayload {
    timeline_id: ID,
}

pub(crate) struct Mutation;

#[Object]
impl Mutation {
    async fn create_timeline(
        &self,
        cx: &Context<'_>,
        input: CreateTimelineInput,
    ) -> async_graphql::Result<CreateTimelinePayload> {
        let output = registry(cx)
            .create_timeline(CreateTimelineCommand {
                subscriber_id: subscriber_id(cx),
                name: input.name,
                filter_expression: input.filter_expression,
            })
            .await?;
        Ok(CreateTimelinePayload {
            timeline_id: ID(output.timeline_id.to_string()),
        })
    }

    async fn subscribe_feed(
        &self,
        cx: &Context<'_>,
        input: SubscribeFeedInput,
    ) -> async_graphql::Result<SubscribeFeedPayload> {
        let subscriber_id = subscriber_id(cx);
        let crawl_policy = input
            .crawl_policy
            .map(CrawlPolicyInput::into_policy)
            .transpose()?;
        let out = registry(cx)
            .subscribe(SubscribeFeedCommand {
                subscriber_id,
                feed_url: input.url,
                labels: input.labels.unwrap_or_default().0,
                crawl_policy,
            })
            .await?;

        Ok(out.into())
    }

    async fn unsubscribe_feed(
        &self,
        cx: &Context<'_>,
        input: UnsubscribeFeedInput,
    ) -> async_graphql::Result<UnsubscribeFeedPayload> {
        let out = registry(cx)
            .unsubscribe(UnsubscribeFeedCommand {
                subscriber_id: subscriber_id(cx),
                feed_url: input.url,
            })
            .await?;
        let (url, disposition) = match out.outcome {
            UnsubscribeOutcome::Unsubscribed(subscription) => {
                (subscription.feed_url, UnsubscribeDisposition::Unsubscribed)
            }
        };

        Ok(UnsubscribeFeedPayload {
            status: ResponseStatus::ok(),
            url,
            disposition,
        })
    }
}
