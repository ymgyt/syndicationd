use std::sync::Arc;

use client::{FeedUrl, SyndApiError, payload};
use futures_util::future::BoxFuture;

pub type FeedApiRef = Arc<dyn FeedApi>;

/// Active feed-event watch returned by a `FeedApi`.
pub trait FeedEventWatch: Send {
    fn next_event(&mut self) -> BoxFuture<'_, Result<client::Event, SyndApiError>>;
}

/// Outbound feed capability required by the terminal application workflow.
pub trait FeedApi: Send + Sync + 'static {
    fn get_subscription(
        &self,
        subscription_id: payload::SubscriptionId,
    ) -> BoxFuture<'static, Result<Option<payload::SubscriptionPayload>, SyndApiError>>;

    fn list_subscriptions(
        &self,
        request: payload::ListSubscriptionsInput,
    ) -> BoxFuture<'static, Result<payload::ListSubscriptionsOutput, SyndApiError>>;

    fn subscribe_feed(
        &self,
        input: payload::SubscribeFeedInput,
    ) -> BoxFuture<'static, Result<payload::SubscribeFeedOutput, SyndApiError>>;

    fn unsubscribe_feed(&self, url: FeedUrl) -> BoxFuture<'static, Result<(), SyndApiError>>;

    fn list_timelines(&self) -> BoxFuture<'static, Result<Vec<payload::Timeline>, SyndApiError>>;

    fn create_timeline(
        &self,
        input: payload::CreateTimelineInput,
    ) -> BoxFuture<'static, Result<payload::CreateTimelineOutput, SyndApiError>>;

    fn list_timeline_entries(
        &self,
        request: payload::ListTimelineEntriesInput,
    ) -> BoxFuture<'static, Result<payload::ListTimelineEntriesOutput, SyndApiError>>;

    fn list_timeline_changes(
        &self,
        timeline_id: payload::TimelineId,
        since: i64,
        first: i64,
    ) -> BoxFuture<'static, Result<payload::ListTimelineChangesOutput, SyndApiError>>;

    fn watch_feed_events(
        &self,
    ) -> BoxFuture<'static, Result<Box<dyn FeedEventWatch>, SyndApiError>>;
}
