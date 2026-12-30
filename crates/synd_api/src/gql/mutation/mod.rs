use async_graphql::{Context, Enum, Error, ID, InputObject, Json, Object, SimpleObject};
use synd_domain::timeline::TimelineName;
use synd_feed::types::{FeedUrl, SubscriptionLabels, Time};
use synd_registry::{
    CreateTimelineCommand, CreateTimelineOutput, SubscribeFeedCommand, SubscribeFeedOutput,
    SubscribeOutcome, UnsubscribeFeedCommand, UnsubscribeFeedOutput, UnsubscribeOutcome,
    crawl::policy::{CrawlPolicy, PollingInterval, PollingPolicy},
};

use crate::gql::{adaptor::Gql, registry, subscriber_id};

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
struct SubscribeInput {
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

#[Object(name = "SubscribeOutput")]
impl Gql<SubscribeFeedOutput> {
    async fn status(&self) -> ResponseStatus {
        ResponseStatus::ok()
    }

    async fn url(&self) -> &FeedUrl {
        &self.0.subscription.feed_url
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
struct UnsubscribeInput {
    url: FeedUrl,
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

#[derive(InputObject)]
struct CreateTimelineInput {
    name: Gql<TimelineName>,
    filter_expression: String,
}

#[Object(name = "CreateTimelinePayload")]
impl Gql<CreateTimelineOutput> {
    async fn timeline_id(&self) -> ID {
        ID(self.0.timeline_id.to_string())
    }
}

pub(crate) struct MutationRoot;

#[Object]
impl MutationRoot {
    async fn create_timeline(
        &self,
        cx: &Context<'_>,
        input: CreateTimelineInput,
    ) -> async_graphql::Result<Gql<CreateTimelineOutput>> {
        let output = registry(cx)
            .create_timeline(CreateTimelineCommand {
                subscriber_id: subscriber_id(cx),
                name: input.name.0,
                filter_expression: input.filter_expression.into(),
            })
            .await?;
        Ok(Gql(output))
    }

    async fn subscribe(
        &self,
        cx: &Context<'_>,
        input: SubscribeInput,
    ) -> async_graphql::Result<Gql<SubscribeFeedOutput>> {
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

        Ok(Gql(out))
    }

    async fn unsubscribe(
        &self,
        cx: &Context<'_>,
        input: UnsubscribeInput,
    ) -> async_graphql::Result<Gql<UnsubscribeFeedOutput>> {
        let out = registry(cx)
            .unsubscribe(UnsubscribeFeedCommand {
                subscriber_id: subscriber_id(cx),
                feed_url: input.url,
            })
            .await?;
        Ok(Gql(out))
    }
}
