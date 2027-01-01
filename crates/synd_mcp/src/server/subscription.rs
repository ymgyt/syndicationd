use client::{
    FeedUrl, SubscriptionLabels,
    payload::{
        self, Connection, Pagination, Sort, SortDirection, SubscribeFeedInput,
        SubscribeFeedPayload, SubscribeOutcome, SubscriptionId, SubscriptionSortKey,
        SubscriptionsRequest,
    },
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
        description = "Subscribe to a feed by URL using default settings. An existing subscription is updated to those settings."
    )]
    async fn subscribe_feed(
        &self,
        Parameters(input): Parameters<SubscribeInput>,
    ) -> Result<Json<SubscribeOutput>, ToolError> {
        let request = SubscribeFeedInput::try_from(input)?;
        let response = self.session.client().await?.subscribe_feed(request).await?;
        Ok(Json(response.into()))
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

impl From<payload::Subscription> for Subscription {
    fn from(subscription: payload::Subscription) -> Self {
        Self {
            id: subscription.id,
            url: subscription.feed.url.to_string(),
            title: subscription.feed.title,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
struct SubscribeInput {
    /// RSS or Atom feed URL.
    url: String,
}

impl TryFrom<SubscribeInput> for SubscribeFeedInput {
    type Error = ToolError;

    fn try_from(input: SubscribeInput) -> Result<Self, Self::Error> {
        Ok(Self {
            url: FeedUrl::parse(&input.url)?,
            labels: SubscriptionLabels::default(),
            crawl_policy: None,
        })
    }
}

// Reports the outcome of a successful subscribe, including unfamiliar dispositions.
#[derive(Serialize, JsonSchema)]
struct SubscribeOutput {
    url: String,
    disposition: String,
}

impl From<SubscribeFeedPayload> for SubscribeOutput {
    fn from(response: SubscribeFeedPayload) -> Self {
        let disposition = match response.outcome {
            SubscribeOutcome::Requested { .. } => "requested".into(),
            SubscribeOutcome::Changed => "changed".into(),
            SubscribeOutcome::Unchanged => "unchanged".into(),
            SubscribeOutcome::Other(value) => value,
        };
        Self {
            url: response.url.to_string(),
            disposition,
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
