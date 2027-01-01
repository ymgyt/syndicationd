use client::payload::{
    self, Connection, Pagination, Sort, SortDirection, SubscribeFeedInput, SubscribeFeedOutput,
    SubscriptionId, SubscriptionSortKey, SubscriptionsRequest,
};
use rmcp::{Json, handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::McpServer;
use crate::error::ToolError;

#[tool_router(router = subscription_tools, vis = "pub(super)")]
impl McpServer {
    #[tool(
        description = "List established feed subscriptions, newest first.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_subscriptions(
        &self,
        Parameters(pagination): Parameters<Pagination>,
    ) -> Result<Json<Connection<Subscription>>, ToolError> {
        let request = SubscriptionsRequest {
            sort: Sort {
                key: SubscriptionSortKey::SubscribedAt,
                direction: SortDirection::Desc,
            },
            pagination,
        };
        let subscriptions = self
            .session
            .client()
            .await?
            .list_subscriptions(request)
            .await?;
        Ok(Json(subscriptions.map(Subscription::from)))
    }

    #[tool(
        description = "Request a feed subscription. Omit labels for an empty set and crawl_policy for the server default. For new or pending requests, outcome.requested contains the request ID and acceptance time. An established subscription returns outcome `unchanged`. Fails if an existing subscription or pending request has different settings."
    )]
    async fn subscribe_feed(
        &self,
        Parameters(input): Parameters<SubscribeFeedInput>,
    ) -> Result<Json<SubscribeFeedOutput>, ToolError> {
        let response = self.session.client().await?.subscribe_feed(input).await?;
        Ok(Json(response))
    }

    #[tool(
        description = "Unsubscribe using the subscription ID returned by list_subscriptions.",
        annotations(destructive_hint = true, open_world_hint = false)
    )]
    async fn unsubscribe_feed(
        &self,
        Parameters(input): Parameters<UnsubscribeInput>,
    ) -> Result<Json<UnsubscribeOutput>, ToolError> {
        self.session
            .client()
            .await?
            .unsubscribe(input.subscription_id)
            .await?;
        Ok(Json(UnsubscribeOutput {
            subscription_id: input.subscription_id,
        }))
    }
}

#[derive(Serialize, JsonSchema)]
struct Subscription {
    #[schemars(with = "String", extend("format" = "uuid"))]
    id: SubscriptionId,
    url: String,
    title: Option<String>,
}

impl From<payload::SubscriptionPayload> for Subscription {
    fn from(payload: payload::SubscriptionPayload) -> Self {
        Self {
            id: payload.subscription.id,
            url: payload.feed.url().to_string(),
            title: payload.feed.title().map(|title| title.as_str().to_owned()),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
struct UnsubscribeInput {
    #[schemars(with = "String", extend("format" = "uuid"))]
    subscription_id: SubscriptionId,
}

#[derive(Serialize, JsonSchema)]
struct UnsubscribeOutput {
    #[schemars(with = "String", extend("format" = "uuid"))]
    subscription_id: SubscriptionId,
}
