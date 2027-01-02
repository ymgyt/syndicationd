use client::{Client, EventWatch, SyndApiError, payload};
use domain::event::Event;
use futures_util::{FutureExt as _, future::BoxFuture};

use super::{FeedApi, RegistryEventWatch};

/// Production `FeedApi` adapter backed by `client::Client`.
pub struct FeedClient {
    client: Client,
}

impl FeedClient {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

impl RegistryEventWatch for EventWatch {
    fn next_event(&mut self) -> BoxFuture<'_, Result<Event, SyndApiError>> {
        async move { EventWatch::next_event(self).await }.boxed()
    }
}

impl FeedApi for FeedClient {
    fn get_subscription(
        &self,
        subscription_id: payload::SubscriptionId,
    ) -> BoxFuture<'static, Result<Option<payload::SubscriptionPayload>, SyndApiError>> {
        let client = self.client.clone();
        async move { client.get_subscription(subscription_id).await }.boxed()
    }

    fn list_subscriptions(
        &self,
        request: payload::ListSubscriptionsInput,
    ) -> BoxFuture<'static, Result<payload::ListSubscriptionsOutput, SyndApiError>> {
        let client = self.client.clone();
        async move { client.list_subscriptions(request).await }.boxed()
    }

    fn subscribe(
        &self,
        input: payload::SubscribeInput,
    ) -> BoxFuture<'static, Result<payload::SubscribeOutput, SyndApiError>> {
        let client = self.client.clone();
        async move { client.subscribe(input).await }.boxed()
    }

    fn unsubscribe(
        &self,
        subscription_id: payload::SubscriptionId,
    ) -> BoxFuture<'static, Result<(), SyndApiError>> {
        let client = self.client.clone();
        async move { client.unsubscribe(subscription_id).await }.boxed()
    }

    fn list_timelines(&self) -> BoxFuture<'static, Result<Vec<payload::Timeline>, SyndApiError>> {
        let client = self.client.clone();
        async move {
            let mut timelines = Vec::new();
            let mut after = None;
            loop {
                let page = client
                    .list_timelines(payload::Pagination { after, first: None })
                    .await?;
                timelines.extend(page.nodes);
                match page.page_info.next_cursor() {
                    Some(cursor) => after = Some(cursor.to_owned()),
                    None => return Ok(timelines),
                }
            }
        }
        .boxed()
    }

    fn create_timeline(
        &self,
        input: payload::CreateTimelineInput,
    ) -> BoxFuture<'static, Result<payload::CreateTimelineOutput, SyndApiError>> {
        let client = self.client.clone();
        async move { client.create_timeline(input).await }.boxed()
    }

    fn list_timeline_entries(
        &self,
        request: payload::ListTimelineEntriesInput,
    ) -> BoxFuture<'static, Result<payload::ListTimelineEntriesOutput, SyndApiError>> {
        let client = self.client.clone();
        async move { client.list_timeline_entries(request).await }.boxed()
    }

    fn list_timeline_entry_changes(
        &self,
        timeline_id: payload::TimelineId,
        since: i64,
        first: i64,
    ) -> BoxFuture<'static, Result<payload::ListTimelineEntryChangesOutput, SyndApiError>> {
        let client = self.client.clone();
        async move {
            client
                .list_timeline_entry_changes(timeline_id, since, first)
                .await
        }
        .boxed()
    }

    fn watch_registry_events(
        &self,
    ) -> BoxFuture<'static, Result<Box<dyn RegistryEventWatch>, SyndApiError>> {
        let client = self.client.clone();
        async move {
            client
                .watch_events()
                .await
                .map(|watch| Box::new(watch) as Box<dyn RegistryEventWatch>)
        }
        .boxed()
    }
}
