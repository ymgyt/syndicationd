use domain::{feed::FeedUrl, subscription::SubscriptionId};
use tracing::instrument;

use super::GraphqlRequest;
use crate::{
    Client, SyndApiError,
    payload::{
        SubscribeFeedInput, SubscribeFeedPayload, Subscription, SubscriptionConnection,
        SubscriptionsRequest, UnsubscribeFeedPayload,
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
const UNSUBSCRIBE_FEED_MUTATION: &str = graphql!(operation: "unsubscribe_feed");

#[derive(Debug, serde::Deserialize)]
struct SubscriptionQueryData<T> {
    output: T,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct GetSubscriptionVariables {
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
        let data: SubscriptionQueryData<GetSubscriptionOutput> = self
            .execute_graphql(&GraphqlRequest::new(
                GET_SUBSCRIPTION_QUERY,
                GetSubscriptionVariables { subscription_id },
            ))
            .await?;
        Ok(data.output.subscription)
    }

    #[instrument(skip(self))]
    pub async fn list_subscriptions(
        &self,
        request: SubscriptionsRequest,
    ) -> Result<SubscriptionConnection, SyndApiError> {
        let data: SubscriptionQueryData<ListSubscriptionsOutput> = self
            .execute_graphql(&GraphqlRequest::new(LIST_SUBSCRIPTIONS_QUERY, &request))
            .await?;
        let page = data.output.subscriptions;
        debug_assert!(page.page_info.advances_from(request.after.as_deref()));
        Ok(page)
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
