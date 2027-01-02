use client::payload::{
    ListSubscriptionsInput, ListSubscriptionsOutput, Pagination, Sort, SortDirection,
    SubscribeInput, SubscribeOutput, SubscriptionId, SubscriptionSortKey,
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
    ) -> Result<Json<ListSubscriptionsOutput>, ToolError> {
        let request = ListSubscriptionsInput {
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
        Ok(Json(subscriptions))
    }

    #[tool(
        description = "Request a feed subscription. Omit labels for an empty set and crawl_policy for the server default. For new or pending requests, outcome.requested contains the request ID and acceptance time. An established subscription returns outcome `unchanged`. Fails if an existing subscription or pending request has different settings."
    )]
    async fn subscribe(
        &self,
        Parameters(input): Parameters<SubscribeInput>,
    ) -> Result<Json<SubscribeOutput>, ToolError> {
        let response = self.session.client().await?.subscribe(input).await?;
        Ok(Json(response))
    }

    #[tool(
        description = "Unsubscribe using subscription.id from a list_subscriptions node.",
        annotations(destructive_hint = true, open_world_hint = false)
    )]
    async fn unsubscribe(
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

#[derive(Deserialize, JsonSchema)]
struct UnsubscribeInput {
    subscription_id: SubscriptionId,
}

#[derive(Serialize, JsonSchema)]
struct UnsubscribeOutput {
    subscription_id: SubscriptionId,
}
