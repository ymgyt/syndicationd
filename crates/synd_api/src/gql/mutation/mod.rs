use async_graphql::{Context, ID, InputObject, Object};
use domain::timeline::TimelineName;
use registry::{
    CreateTimelineCommand, CreateTimelineOutput, SubscribeCommand, SubscribeOutput,
    UnsubscribeCommand, UnsubscribeOutput,
};

use crate::gql::{adaptor::Gql, error::registry_error, registry, scalar::parse_subscription_id};

mod subscription;
use subscription::{SubscribeInput, UnsubscribeInput};

#[derive(InputObject)]
#[graphql(rename_fields = "snake_case")]
struct CreateTimelineInput {
    name: Gql<TimelineName>,
    filter_expression: String,
}

#[Object(name = "CreateTimelineOutput", rename_fields = "snake_case")]
impl Gql<CreateTimelineOutput> {
    async fn timeline_id(&self) -> ID {
        ID(self.0.timeline_id.to_string())
    }
}

pub(crate) struct MutationRoot;

#[Object(rename_fields = "snake_case", rename_args = "snake_case")]
impl MutationRoot {
    async fn create_timeline(
        &self,
        cx: &Context<'_>,
        input: CreateTimelineInput,
    ) -> async_graphql::Result<Gql<CreateTimelineOutput>> {
        let command = CreateTimelineCommand::builder()
            .name(input.name.0)
            .filter_expression(input.filter_expression.into())
            .build();
        let output = registry(cx)
            .create_timeline(command)
            .await
            .map_err(registry_error)?;
        Ok(Gql(output))
    }

    async fn subscribe(
        &self,
        cx: &Context<'_>,
        input: SubscribeInput,
    ) -> async_graphql::Result<Gql<SubscribeOutput>> {
        let crawl_policy = input.crawl_policy()?;
        let command = SubscribeCommand::builder()
            .feed_url(input.url.0)
            .labels(input.labels.unwrap_or_default().0)
            .maybe_crawl_policy(crawl_policy)
            .build();
        let out = registry(cx)
            .subscribe(command)
            .await
            .map_err(registry_error)?;

        Ok(Gql(out))
    }

    async fn unsubscribe(
        &self,
        cx: &Context<'_>,
        input: UnsubscribeInput,
    ) -> async_graphql::Result<Gql<UnsubscribeOutput>> {
        let command = UnsubscribeCommand::builder()
            .subscription_id(parse_subscription_id(&input.subscription_id)?)
            .build();
        let out = registry(cx)
            .unsubscribe(command)
            .await
            .map_err(registry_error)?;
        Ok(Gql(out))
    }
}
