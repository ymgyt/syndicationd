use std::{collections::VecDeque, future, sync::Mutex};

use client::{FeedUrl, SyndApiError, payload};
use futures_util::{FutureExt as _, future::BoxFuture};

use super::{FeedApi, FeedEventWatch};

pub enum MockFeedApiResponse {
    GetSubscription(
        payload::SubscriptionId,
        Result<Option<Box<payload::SubscriptionPayload>>, SyndApiError>,
    ),
    Subscription(Result<payload::ListSubscriptionsOutput, SyndApiError>),
    SubscribeFeed(Result<payload::SubscribeFeedOutput, SyndApiError>),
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
    TimelineChanges(
        payload::TimelineId,
        Result<payload::ListTimelineChangesOutput, SyndApiError>,
    ),
    FeedEvents(Result<Vec<client::Event>, SyndApiError>),
}

/// In-memory `FeedApi` implementation for terminal workflow tests.
pub struct MockFeedApi {
    responses: Mutex<VecDeque<MockFeedApiResponse>>,
}

struct MockFeedEventWatch {
    events: VecDeque<client::Event>,
}

impl FeedEventWatch for MockFeedEventWatch {
    fn next_event(&mut self) -> BoxFuture<'_, Result<client::Event, SyndApiError>> {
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

    fn subscribe_feed(
        &self,
        _input: payload::SubscribeFeedInput,
    ) -> BoxFuture<'static, Result<payload::SubscribeFeedOutput, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::SubscribeFeed(_)))
        {
            Ok(MockFeedApiResponse::SubscribeFeed(result)) => result,
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn unsubscribe_feed(&self, _url: FeedUrl) -> BoxFuture<'static, Result<(), SyndApiError>> {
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
            .pop_response(|response| matches!(response, MockFeedApiResponse::CreateTimeline(name, _) if name == &input.name))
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

    fn list_timeline_changes(
        &self,
        timeline_id: payload::TimelineId,
        _since: i64,
        _first: i64,
    ) -> BoxFuture<'static, Result<payload::ListTimelineChangesOutput, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::TimelineChanges(id, _) if *id == timeline_id))
        {
            Ok(MockFeedApiResponse::TimelineChanges(_, result)) => result,
            Ok(_) => Err(Self::mismatch()),
            Err(err) => Err(err),
        };
        future::ready(result).boxed()
    }

    fn watch_feed_events(
        &self,
    ) -> BoxFuture<'static, Result<Box<dyn FeedEventWatch>, SyndApiError>> {
        let result = match self
            .pop_response(|response| matches!(response, MockFeedApiResponse::FeedEvents(_)))
        {
            Ok(MockFeedApiResponse::FeedEvents(Ok(events))) => Ok(Box::new(MockFeedEventWatch {
                events: events.into(),
            })
                as Box<dyn FeedEventWatch>),
            Ok(MockFeedApiResponse::FeedEvents(Err(err))) | Err(err) => Err(err),
            Ok(_) => Err(Self::mismatch()),
        };
        future::ready(result).boxed()
    }
}
