use std::sync::Arc;

use client::{SyndApiError, payload};
use domain::event::Event;
use futures_util::future::BoxFuture;

pub type FeedApiRef = Arc<dyn FeedApi>;

/// Active registry event watch returned by a `FeedApi`.
pub trait RegistryEventWatch: Send {
    fn next_event(&mut self) -> BoxFuture<'_, Result<Event, SyndApiError>>;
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

    fn subscribe(
        &self,
        input: payload::SubscribeInput,
    ) -> BoxFuture<'static, Result<payload::SubscribeOutput, SyndApiError>>;

    fn unsubscribe(
        &self,
        subscription_id: payload::SubscriptionId,
    ) -> BoxFuture<'static, Result<(), SyndApiError>>;

    fn list_timelines(&self) -> BoxFuture<'static, Result<Vec<payload::Timeline>, SyndApiError>>;

    fn create_timeline(
        &self,
        input: payload::CreateTimelineInput,
    ) -> BoxFuture<'static, Result<payload::CreateTimelineOutput, SyndApiError>>;

    fn list_timeline_entries(
        &self,
        request: payload::ListTimelineEntriesInput,
    ) -> BoxFuture<'static, Result<payload::ListTimelineEntriesOutput, SyndApiError>>;

    fn list_timeline_entry_changes(
        &self,
        timeline_id: payload::TimelineId,
        since: i64,
        first: i64,
    ) -> BoxFuture<'static, Result<payload::ListTimelineEntryChangesOutput, SyndApiError>>;

    fn watch_registry_events(
        &self,
    ) -> BoxFuture<'static, Result<Box<dyn RegistryEventWatch>, SyndApiError>>;
}
