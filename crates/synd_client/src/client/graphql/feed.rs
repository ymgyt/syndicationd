use domain::{feed::FeedUrl, subscription::SubscriptionId};
use tracing::instrument;

use super::GraphqlRequest;
use crate::{
    Client, SyndApiError,
    payload::{
        ResponseCode, ResponseStatus, SubscribeFeedInput, SubscribeFeedPayload, Subscription,
        SubscriptionConnection, SubscriptionsRequest, UnsubscribeFeedPayload,
    },
};

const GET_SUBSCRIPTION_QUERY: &str = graphql!(
    operation: "get_subscription",
    fragments: ["subscribed_feed", "entry", "link"],
);
const LIST_SUBSCRIPTIONS_QUERY: &str = graphql!(
    operation: "list_subscriptions",
    fragments: ["subscribed_feed", "entry", "link"],
);
const SUBSCRIBE_FEED_MUTATION: &str = graphql!(operation: "subscribe_feed");
const UNSUBSCRIBE_MUTATION: &str = graphql!(operation: "unsubscribe");
const UNSUBSCRIBE_FEED_MUTATION: &str = graphql!(operation: "unsubscribe_feed");

#[derive(Debug, serde::Deserialize)]
struct SubscriptionData<T> {
    output: T,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SubscriptionIdVariables {
    subscription_id: SubscriptionId,
}

#[derive(Debug, serde::Deserialize)]
struct GetSubscriptionOutput {
    subscription: Option<Subscription>,
}

#[derive(Debug, serde::Deserialize)]
struct ListSubscriptionsOutput {
    subscriptions: SubscriptionConnection,
}

#[derive(Debug, serde::Serialize)]
struct SubscribeFeedVariables {
    input: SubscribeFeedInput,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubscribeFeedData {
    subscribe_feed: SubscribeFeedPayload,
}

impl From<SubscribeFeedData> for SubscribeFeedPayload {
    fn from(data: SubscribeFeedData) -> Self {
        data.subscribe_feed
    }
}

#[derive(Debug, serde::Deserialize)]
struct UnsubscribeOutput {
    status: ResponseStatus,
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
    unsubscribe_feed: UnsubscribeFeedPayload,
}

impl From<UnsubscribeFeedData> for UnsubscribeFeedPayload {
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
    ) -> Result<Option<Subscription>, SyndApiError> {
        let data: SubscriptionData<GetSubscriptionOutput> = self
            .execute_graphql(&GraphqlRequest::new(
                GET_SUBSCRIPTION_QUERY,
                SubscriptionIdVariables { subscription_id },
            ))
            .await?;
        Ok(data.output.subscription)
    }

    #[instrument(skip(self))]
    pub async fn list_subscriptions(
        &self,
        request: SubscriptionsRequest,
    ) -> Result<SubscriptionConnection, SyndApiError> {
        let data: SubscriptionData<ListSubscriptionsOutput> = self
            .execute_graphql(&GraphqlRequest::new(LIST_SUBSCRIPTIONS_QUERY, request))
            .await?;
        Ok(data.output.subscriptions)
    }

    #[instrument(skip(self))]
    pub async fn subscribe_feed(
        &self,
        input: SubscribeFeedInput,
    ) -> Result<SubscribeFeedPayload, SyndApiError> {
        let data: SubscribeFeedData = self
            .execute_graphql(&GraphqlRequest::new(
                SUBSCRIBE_FEED_MUTATION,
                SubscribeFeedVariables { input },
            ))
            .await?;
        Ok(data.into())
    }

    /// Removes the specified subscription and returns success when the server reports OK.
    #[instrument(skip(self))]
    pub async fn unsubscribe(&self, subscription_id: SubscriptionId) -> Result<(), SyndApiError> {
        let data: SubscriptionData<UnsubscribeOutput> = self
            .execute_graphql(&GraphqlRequest::new(
                UNSUBSCRIBE_MUTATION,
                SubscriptionIdVariables { subscription_id },
            ))
            .await?;
        match data.output.status.code {
            ResponseCode::Ok => Ok(()),
            code => Err(SyndApiError::UnsubscribeFailed(code)),
        }
    }

    #[instrument(skip(self))]
    pub async fn unsubscribe_feed(
        &self,
        url: FeedUrl,
    ) -> Result<UnsubscribeFeedPayload, SyndApiError> {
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
