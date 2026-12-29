use synd_feed::types::FeedUrl;
use tracing::instrument;

use super::GraphqlRequest;
use crate::{
    Client, SyndApiError,
    payload::{
        SubscribeFeedInput, SubscribeFeedPayload, SubscribedFeed, SubscriptionPayload,
        UnsubscribeFeedPayload,
    },
};

const GET_SUBSCRIPTION_QUERY: &str = concat!(
    include_str!("query/get_subscription.gql"),
    include_str!("query/subscribed_feed.gql"),
);
const LIST_SUBSCRIPTIONS_QUERY: &str = concat!(
    include_str!("query/list_subscriptions.gql"),
    include_str!("query/subscribed_feed.gql"),
);
const SUBSCRIBE_FEED_MUTATION: &str = include_str!("query/subscribe_feed.gql");
const UNSUBSCRIBE_FEED_MUTATION: &str = include_str!("query/unsubscribe_feed.gql");

#[derive(Debug, serde::Deserialize)]
struct SubscriptionQueryData<T> {
    output: T,
}

#[derive(Debug, serde::Serialize)]
struct GetSubscriptionVariables<'a> {
    url: &'a FeedUrl,
}

#[derive(Debug, serde::Deserialize)]
struct GetSubscriptionOutput {
    subscription: Option<SubscribedFeed>,
}

#[derive(Debug, serde::Serialize)]
struct ListSubscriptionsVariables {
    after: Option<String>,
    first: Option<i64>,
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
    /// Returns the established subscription, or `None` if absent or still pending.
    #[instrument(skip(self, url))]
    pub async fn get_subscription(
        &self,
        url: &FeedUrl,
    ) -> Result<Option<SubscribedFeed>, SyndApiError> {
        let data: SubscriptionQueryData<GetSubscriptionOutput> = self
            .execute_graphql(&GraphqlRequest::new(
                GET_SUBSCRIPTION_QUERY,
                GetSubscriptionVariables { url },
            ))
            .await?
            .require_complete()?;
        Ok(data.output.subscription)
    }

    #[instrument(skip(self))]
    pub async fn list_subscriptions(
        &self,
        after: Option<String>,
        first: Option<i64>,
    ) -> Result<SubscriptionPayload, SyndApiError> {
        let data: SubscriptionQueryData<SubscriptionPayload> = self
            .execute_graphql(&GraphqlRequest::new(
                LIST_SUBSCRIPTIONS_QUERY,
                ListSubscriptionsVariables { after, first },
            ))
            .await?
            .require_complete()?;
        Ok(data.output)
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
            .await?
            .require_complete()?;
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
            .await?
            .require_complete()?;
        Ok(data.into())
    }
}
