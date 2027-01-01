use domain::{feed::FeedUrl, subscription::SubscriptionId};
use tracing::instrument;

use super::GraphqlRequest;
use crate::{
    Client, SyndApiError,
    payload::{
        ListSubscriptionsInput, ListSubscriptionsOutput, SubscribeInput, SubscribeOutput,
        SubscriptionPayload, UnsubscribeFeedOutput,
    },
};

const GET_SUBSCRIPTION_QUERY: &str = graphql!(
    operation: "get_subscription",
    fragments: ["subscribed_feed", "subscription", "feed", "entry", "link"],
);
const LIST_SUBSCRIPTIONS_QUERY: &str = graphql!(
    operation: "list_subscriptions",
    fragments: ["subscribed_feed", "subscription", "feed", "entry", "link"],
);
const SUBSCRIBE_MUTATION: &str = graphql!(operation: "subscribe_feed");
const UNSUBSCRIBE_MUTATION: &str = graphql!(operation: "unsubscribe");
const UNSUBSCRIBE_FEED_MUTATION: &str = graphql!(operation: "unsubscribe_feed");

#[derive(Debug, serde::Deserialize)]
struct SubscriptionData<T> {
    output: T,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct SubscriptionIdFields {
    subscription_id: SubscriptionId,
}

#[derive(Debug, serde::Deserialize)]
struct GetSubscriptionFields {
    subscription: Option<SubscriptionPayload>,
}

#[derive(Debug, serde::Deserialize)]
struct ListSubscriptionsFields {
    subscriptions: ListSubscriptionsOutput,
}

#[derive(Debug, serde::Serialize)]
struct SubscribeVariables {
    input: SubscribeInput,
}

#[derive(Debug, serde::Deserialize)]
struct SubscribeData {
    #[serde(deserialize_with = "SubscribeOutput::deserialize_graphql")]
    subscribe: SubscribeOutput,
}

#[derive(Debug, serde::Serialize)]
struct UnsubscribeFeedVariables {
    input: UnsubscribeFeedInput,
}

#[derive(Debug, serde::Serialize)]
struct UnsubscribeFeedInput {
    url: FeedUrl,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnsubscribeFeedData {
    unsubscribe_feed: UnsubscribeFeedOutput,
}

impl From<UnsubscribeFeedData> for UnsubscribeFeedOutput {
    fn from(data: UnsubscribeFeedData) -> Self {
        data.unsubscribe_feed
    }
}

impl Client {
    /// Returns the established subscription, or `None` if it no longer exists.
    #[instrument(skip(self))]
    pub async fn get_subscription(
        &self,
        subscription_id: SubscriptionId,
    ) -> Result<Option<SubscriptionPayload>, SyndApiError> {
        let data: SubscriptionData<GetSubscriptionFields> = self
            .execute_graphql(&GraphqlRequest::new(
                GET_SUBSCRIPTION_QUERY,
                SubscriptionIdFields { subscription_id },
            ))
            .await?;
        Ok(data.output.subscription)
    }

    #[instrument(skip(self))]
    pub async fn list_subscriptions(
        &self,
        request: ListSubscriptionsInput,
    ) -> Result<ListSubscriptionsOutput, SyndApiError> {
        let data: SubscriptionData<ListSubscriptionsFields> = self
            .execute_graphql(&GraphqlRequest::new(LIST_SUBSCRIPTIONS_QUERY, request))
            .await?;
        Ok(data.output.subscriptions)
    }

    #[instrument(skip(self))]
    pub async fn subscribe(&self, input: SubscribeInput) -> Result<SubscribeOutput, SyndApiError> {
        let data: SubscribeData = self
            .execute_graphql(&GraphqlRequest::new(
                SUBSCRIBE_MUTATION,
                SubscribeVariables { input },
            ))
            .await?;
        Ok(data.subscribe)
    }

    /// Removes the specified subscription.
    #[instrument(skip(self))]
    pub async fn unsubscribe(&self, subscription_id: SubscriptionId) -> Result<(), SyndApiError> {
        let _: SubscriptionData<SubscriptionIdFields> = self
            .execute_graphql(&GraphqlRequest::new(
                UNSUBSCRIBE_MUTATION,
                SubscriptionIdFields { subscription_id },
            ))
            .await?;
        Ok(())
    }

    #[instrument(skip(self))]
    pub async fn unsubscribe_feed(
        &self,
        url: FeedUrl,
    ) -> Result<UnsubscribeFeedOutput, SyndApiError> {
        let data: UnsubscribeFeedData = self
            .execute_graphql(&GraphqlRequest::new(
                UNSUBSCRIBE_FEED_MUTATION,
                UnsubscribeFeedVariables {
                    input: UnsubscribeFeedInput { url },
                },
            ))
            .await?;
        Ok(data.into())
    }
}
