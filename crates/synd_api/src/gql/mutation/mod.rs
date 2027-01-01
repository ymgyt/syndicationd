use async_graphql::{Context, Enum, ID, InputObject, Object, SimpleObject};
use domain::timeline::TimelineName;
use registry::{
    CreateTimelineCommand, CreateTimelineOutput, SubscribeCommand, SubscribeFeedOutput,
    UnsubscribeFeedCommand, UnsubscribeFeedOutput,
};

use crate::gql::{adaptor::Gql, error::registry_error, registry, scalar::parse_subscription_id};

mod subscription;
use subscription::{CrawlPolicyInput, SubscribeInput, UnsubscribeInput};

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
                name: input.name.0,
                filter_expression: input.filter_expression.into(),
            })
            .await
            .map_err(registry_error)?;
        Ok(Gql(output))
    }

    async fn subscribe(
        &self,
        cx: &Context<'_>,
        input: SubscribeInput,
    ) -> async_graphql::Result<Gql<SubscribeFeedOutput>> {
        let crawl_policy = input
            .crawl_policy
            .map(CrawlPolicyInput::into_policy)
            .transpose()?;
        let out = registry(cx)
            .subscribe(SubscribeCommand {
                feed_url: input.url.0,
                labels: input.labels.unwrap_or_default().0,
                crawl_policy,
            })
            .await
            .map_err(registry_error)?;

        Ok(Gql(out))
    }

    async fn unsubscribe(
        &self,
        cx: &Context<'_>,
        input: UnsubscribeInput,
    ) -> async_graphql::Result<Gql<UnsubscribeFeedOutput>> {
        let out = registry(cx)
            .unsubscribe(UnsubscribeFeedCommand {
                subscription_id: parse_subscription_id(&input.subscription_id)?,
            })
            .await
            .map_err(registry_error)?;
        Ok(Gql(out))
    }
}
