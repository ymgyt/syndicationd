use futures_util::{FutureExt as _, future::BoxFuture};
use synd_client::{Client, FeedEventWatch as ClientFeedEventWatch, FeedUrl, SyndApiError, payload};

use super::{FeedApi, FeedEventWatch};

/// Production `FeedApi` adapter backed by `synd_client::Client`.
pub struct FeedClient {
    client: Client,
}

impl FeedClient {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

impl FeedEventWatch for ClientFeedEventWatch {
    fn next_event(&mut self) -> BoxFuture<'_, Result<synd_client::Event, SyndApiError>> {
        async move { ClientFeedEventWatch::next_event(self).await }.boxed()
    }
}

impl FeedApi for FeedClient {
    fn get_subscription(
        &self,
        subscription_id: payload::SubscriptionId,
    ) -> BoxFuture<'static, Result<Option<payload::Subscription>, SyndApiError>> {
        let client = self.client.clone();
        async move { client.get_subscription(subscription_id).await }.boxed()
    }

    fn list_subscriptions(
        &self,
        after: Option<String>,
        first: Option<i64>,
    ) -> BoxFuture<'static, Result<payload::SubscriptionConnection, SyndApiError>> {
        let client = self.client.clone();
        let request = payload::SubscriptionsRequest {
            sort: payload::Sort {
                key: payload::SubscriptionSortKey::SubscribedAt,
                direction: payload::SortDirection::Desc,
            },
            after,
            first,
        };
        async move { client.list_subscriptions(request).await }.boxed()
    }

    fn subscribe_feed(
        &self,
        input: payload::SubscribeFeedInput,
    ) -> BoxFuture<'static, Result<payload::SubscribeFeedPayload, SyndApiError>> {
        let client = self.client.clone();
        async move { client.subscribe_feed(input).await }.boxed()
    }

    fn unsubscribe_feed(&self, url: FeedUrl) -> BoxFuture<'static, Result<(), SyndApiError>> {
        let client = self.client.clone();
        async move { client.unsubscribe_feed(url).await.map(|_| ()) }.boxed()
    }

    fn list_timelines(&self) -> BoxFuture<'static, Result<Vec<payload::Timeline>, SyndApiError>> {
        let client = self.client.clone();
        async move { client.list_timelines().await }.boxed()
    }

    fn create_timeline(
        &self,
        input: payload::CreateTimelineInput,
    ) -> BoxFuture<'static, Result<payload::CreateTimelinePayload, SyndApiError>> {
        let client = self.client.clone();
        async move { client.create_timeline(input).await }.boxed()
    }

    fn fetch_timeline_entries(
        &self,
        request: payload::TimelineEntriesRequest,
    ) -> BoxFuture<'static, Result<payload::TimelineEntryConnection, SyndApiError>> {
        let client = self.client.clone();
        async move { client.fetch_timeline_entries(request).await }.boxed()
    }

    fn fetch_timeline_changes(
        &self,
        timeline_id: payload::TimelineId,
        since: i64,
        first: i64,
    ) -> BoxFuture<'static, Result<payload::TimelineChangesPayload, SyndApiError>> {
        let client = self.client.clone();
        async move {
            client
                .fetch_timeline_changes(timeline_id, since, first)
                .await
        }
        .boxed()
    }

    fn watch_feed_events(
        &self,
    ) -> BoxFuture<'static, Result<Box<dyn FeedEventWatch>, SyndApiError>> {
        let client = self.client.clone();
        async move {
            client
                .watch_feed_events()
                .await
                .map(|watch| Box::new(watch) as Box<dyn FeedEventWatch>)
        }
        .boxed()
    }
}
