use std::{collections::VecDeque, future, sync::Mutex};

use client::{SyndApiError, payload};
use domain::event::Event;
use futures_util::{FutureExt as _, future::BoxFuture};

use super::{FeedApi, RegistryEventWatch};

pub enum MockFeedApiResponse {
    GetSubscription(
        payload::SubscriptionId,
        Result<Option<Box<payload::SubscriptionPayload>>, SyndApiError>,
    ),
    Subscription(Result<payload::ListSubscriptionsOutput, SyndApiError>),
    Subscribe(Result<payload::SubscribeOutput, SyndApiError>),
    UnsubscribeFeed(Result<(), SyndApiError>),
    Timelines(Result<Vec<payload::Timeline>, SyndApiError>),
    CreateTimeline(
        payload::TimelineName,
        Result<payload::CreateTimelineOutput, SyndApiError>,
    ),
    TimelineEntries(
        payload::TimelineId,
        Result<payload::ListTimelineEntriesOutput, SyndApiError>,
    ),
    TimelineEntryChanges(
        payload::TimelineId,
        Result<payload::ListTimelineEntryChangesOutput, SyndApiError>,
    ),
    RegistryEvents(Result<Vec<Event>, SyndApiError>),
}

/// In-memory `FeedApi` implementation for terminal workflow tests.
pub struct MockFeedApi {
    responses: Mutex<VecDeque<MockFeedApiResponse>>,
}

struct MockRegistryEventWatch {
    events: VecDeque<Event>,
}

impl RegistryEventWatch for MockRegistryEventWatch {
    fn next_event(&mut self) -> BoxFuture<'_, Result<Event, SyndApiError>> {
        match self.events.pop_front() {
            Some(event) => future::ready(Ok(event)).boxed(),
            None => future::pending().boxed(),
        }
    }
}

impl MockFeedApi {
    pub fn new(responses: impl IntoIterator<Item = MockFeedApiResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().collect()),
        }
    }

    fn pop_response(
        &self,
        mut matches: impl FnMut(&MockFeedApiResponse) -> bool,
    ) -> Result<MockFeedApiResponse, SyndApiError> {
        let mut responses = self
            .responses
            .lock()
            .expect("mock feed API response lock must not be poisoned");

        if let Some(index) = responses.iter().position(&mut matches) {
            return responses
                .remove(index)
                .ok_or(SyndApiError::UnexpectedResponse {
                    context: "mock feed API response queue index is invalid",
                });
        }

        if responses.is_empty() {
            Err(SyndApiError::UnexpectedResponse {
                context: "mock feed API response queue is empty",
            })
        } else {
            Err(Self::mismatch())
        }
    }

    fn mismatch() -> SyndApiError {
        SyndApiError::UnexpectedResponse {
            context: "mock feed API response does not match request",
        }
    }
}

impl FeedApi for MockFeedApi {
    fn get_subscription(
        &self,
        subscription_id: payload::SubscriptionId,
    ) -> BoxFuture<'static, Result<Option<payload::SubscriptionPayload>, SyndApiError>> {
        let result = match self.pop_response(|response| {
            matches!(response, MockFeedApiResponse::GetSubscription(key, _) if key == &subscription_id)
        }) {
            Ok(MockFeedApiResponse::GetSubscription(_, result)) => result.map(|feed| feed.map(|feed| *feed)),
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn list_subscriptions(
        &self,
        _request: payload::ListSubscriptionsInput,
    ) -> BoxFuture<'static, Result<payload::ListSubscriptionsOutput, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::Subscription(_)))
        {
            Ok(MockFeedApiResponse::Subscription(result)) => result,
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn subscribe(
        &self,
        _input: payload::SubscribeInput,
    ) -> BoxFuture<'static, Result<payload::SubscribeOutput, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::Subscribe(_)))
        {
            Ok(MockFeedApiResponse::Subscribe(result)) => result,
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn unsubscribe(
        &self,
        _subscription_id: payload::SubscriptionId,
    ) -> BoxFuture<'static, Result<(), SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::UnsubscribeFeed(_)))
        {
            Ok(MockFeedApiResponse::UnsubscribeFeed(result)) => result,
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn list_timelines(&self) -> BoxFuture<'static, Result<Vec<payload::Timeline>, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::Timelines(_)))
        {
            Ok(MockFeedApiResponse::Timelines(result)) => result,
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn create_timeline(
        &self,
        input: payload::CreateTimelineInput,
    ) -> BoxFuture<'static, Result<payload::CreateTimelineOutput, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::CreateTimeline(name, _) if name == input.name()))
        {
            Ok(MockFeedApiResponse::CreateTimeline(_, result)) => result,
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn list_timeline_entries(
        &self,
        request: payload::ListTimelineEntriesInput,
    ) -> BoxFuture<'static, Result<payload::ListTimelineEntriesOutput, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::TimelineEntries(id, _) if *id == request.timeline_id()))
        {
            Ok(MockFeedApiResponse::TimelineEntries(_, result)) => result,
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn list_timeline_entry_changes(
        &self,
        timeline_id: payload::TimelineId,
        _since: i64,
        _first: i64,
    ) -> BoxFuture<'static, Result<payload::ListTimelineEntryChangesOutput, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::TimelineEntryChanges(id, _) if *id == timeline_id))
        {
            Ok(MockFeedApiResponse::TimelineEntryChanges(_, result)) => result,
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn watch_registry_events(
        &self,
    ) -> BoxFuture<'static, Result<Box<dyn RegistryEventWatch>, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::RegistryEvents(_)))
        {
            Ok(MockFeedApiResponse::RegistryEvents(Ok(events))) => {
                Ok(Box::new(MockRegistryEventWatch {
                    events: events.into(),
                }) as Box<dyn RegistryEventWatch>)
            }
            Ok(MockFeedApiResponse::RegistryEvents(Err(err))) | Err(err) => Err(err),
            Ok(_) => Err(Self::mismatch()),
        };
        future::ready(result).boxed()
    }
}
