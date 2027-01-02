use client::{FeedUrl, SyndApiError, payload};
use futures_util::FutureExt as _;
use tokio::task::spawn_blocking;
use tracing::debug;

use crate::{
    application::{
        FeedApiRef, Generation, Populate, RequestError, RequestKind, outbound::feed::FeedApi,
    },
    event::{Event, FeedRequestEvent, FeedsEvent},
    types::{preview_change, preview_entry},
};

use super::{
    registry_event_watcher::RegistryEventWatcher,
    request::{RequestContext, RequestFuture},
};

const TIMELINE_WINDOW_PAGE_SIZE: usize = 250;
const TIMELINE_ENTRY_CHANGES_PAGE_SIZE: i64 = 200;

/// Executes feed API requests and owns the long-lived registry event source.
pub(super) struct FeedDriver {
    api: FeedApiRef,
    pub(super) watcher: RegistryEventWatcher,
}

impl FeedDriver {
    pub(super) fn new(api: FeedApiRef) -> Self {
        Self {
            api,
            watcher: RegistryEventWatcher::new(),
        }
    }

    pub(super) fn watch_registry_events(&mut self) {
        self.watcher.start(self.api.clone());
    }

    pub(super) fn subscribe(
        &self,
        context: RequestContext,
        input: payload::SubscribeInput,
    ) -> (RequestKind, RequestFuture) {
        let api = self.api.clone();

        (
            RequestKind::Subscribe {
                url: input.url.clone(),
            },
            async move {
                let response = api
                    .subscribe(input.clone())
                    .await
                    .map_err(RequestError::SyndApi)?;
                emit_feed_event(
                    &context,
                    FeedRequestEvent::SubscribeCompleted {
                        input,
                        outcome: response.outcome,
                    },
                );
                Ok(())
            }
            .boxed(),
        )
    }

    pub(super) fn unsubscribe_feed(
        &self,
        context: RequestContext,
        subscription_id: payload::SubscriptionId,
        url: FeedUrl,
    ) -> (RequestKind, RequestFuture) {
        let api = self.api.clone();

        (
            RequestKind::UnsubscribeFeed {
                subscription_id,
                url,
            },
            async move {
                api.unsubscribe(subscription_id)
                    .await
                    .map_err(RequestError::SyndApi)?;
                emit_feed_event(
                    &context,
                    FeedRequestEvent::FeedUnsubscribed { subscription_id },
                );
                Ok(())
            }
            .boxed(),
        )
    }

    pub(super) fn get_subscription(
        &self,
        context: RequestContext,
        request_id: payload::SubscriptionRequestId,
        subscription_id: payload::SubscriptionId,
    ) -> (RequestKind, RequestFuture) {
        let api = self.api.clone();
        (
            RequestKind::GetSubscription,
            async move {
                if let Some(feed) = api
                    .get_subscription(subscription_id)
                    .await
                    .map_err(RequestError::SyndApi)?
                {
                    emit_feed_event(
                        &context,
                        FeedRequestEvent::SubscriptionFetched {
                            request_id,
                            feed: Box::new(feed),
                        },
                    );
                }
                Ok(())
            }
            .boxed(),
        )
    }

    pub(super) fn list_subscriptions(
        &self,
        context: RequestContext,
        generation: Generation,
        populate: Populate,
        after: Option<String>,
        first: i64,
    ) -> (RequestKind, RequestFuture) {
        let api = self.api.clone();

        (
            RequestKind::ListSubscriptions { generation },
            async move {
                let request = payload::ListSubscriptionsInput::builder()
                    .sort(payload::Sort {
                        key: payload::SubscriptionSortKey::SubscribedAt,
                        direction: payload::SortDirection::Desc,
                    })
                    .pagination(payload::Pagination {
                        after,
                        first: Some(first),
                    })
                    .build();
                let subscription = api
                    .list_subscriptions(request)
                    .await
                    .map_err(RequestError::SyndApi)?;
                emit_feed_event(
                    &context,
                    FeedRequestEvent::SubscriptionsFetched {
                        generation,
                        populate,
                        subscription,
                    },
                );
                Ok(())
            }
            .boxed(),
        )
    }

    pub(super) fn open_initial_timeline(
        &self,
        context: RequestContext,
    ) -> (RequestKind, RequestFuture) {
        let api = self.api.clone();
        (
            RequestKind::OpenInitialTimeline,
            async move {
                let timeline = initial_timeline(api.as_ref())
                    .await
                    .map_err(RequestError::SyndApi)?;
                emit_feed_event(
                    &context,
                    FeedRequestEvent::InitialTimelineOpened {
                        timeline_id: timeline.id(),
                        last_seq: timeline.last_seq(),
                    },
                );
                Ok(())
            }
            .boxed(),
        )
    }

    /// Fetches one bounded timeline window while keeping cursor pagination private.
    pub(super) fn fetch_timeline_window(
        &self,
        context: RequestContext,
        timeline_id: payload::TimelineId,
        limit: usize,
    ) -> (RequestKind, RequestFuture) {
        let api = self.api.clone();

        (
            RequestKind::FetchTimelineWindow { limit },
            async move {
                let mut remaining = limit;
                let mut after: Option<String> = None;
                loop {
                    let first = i64::try_from(remaining.min(TIMELINE_WINDOW_PAGE_SIZE))
                        .expect("timeline page size fits in i64");
                    debug!(
                        first,
                        has_after = after.is_some(),
                        "fetch timeline window chunk"
                    );
                    let request = payload::ListTimelineEntriesInput::builder()
                        .timeline_id(timeline_id)
                        .pagination(payload::Pagination {
                            after: after.clone(),
                            first: Some(first),
                        })
                        .build();
                    let mut page = api
                        .list_timeline_entries(request)
                        .await
                        .map_err(RequestError::SyndApi)?;

                    page.nodes.truncate(remaining);
                    remaining -= page.nodes.len();
                    let entries = generate_previews(page.nodes, preview_entry).await?;
                    let populate = if after.is_none() {
                        Populate::Replace
                    } else {
                        Populate::Append
                    };
                    emit_feed_event(
                        &context,
                        FeedRequestEvent::TimelineWindowChunkFetched { entries, populate },
                    );

                    if remaining == 0
                        || !page
                            .page_info
                            .advance_cursor(&mut after)
                            .map_err(RequestError::SyndApi)?
                    {
                        return Ok(());
                    }
                }
            }
            .boxed(),
        )
    }

    /// Fetches and coalesces all timeline entry changes after `since`.
    pub(super) fn catch_up_timeline(
        &self,
        context: RequestContext,
        timeline_id: payload::TimelineId,
        since: i64,
    ) -> (RequestKind, RequestFuture) {
        let api = self.api.clone();

        (
            RequestKind::CatchUpTimeline { since },
            async move {
                let mut seq = since;
                let mut changes = Vec::new();
                loop {
                    let page = api
                        .list_timeline_entry_changes(
                            timeline_id,
                            seq,
                            TIMELINE_ENTRY_CHANGES_PAGE_SIZE,
                        )
                        .await
                        .map_err(RequestError::SyndApi)?;
                    changes.extend(generate_previews(page.changes, preview_change).await?);
                    seq = page.seq;
                    if !page.has_more {
                        break;
                    }
                }
                emit_feed_event(
                    &context,
                    FeedRequestEvent::TimelineEntryChangesFetched { changes, seq },
                );
                Ok(())
            }
            .boxed(),
        )
    }
}

async fn initial_timeline(api: &dyn FeedApi) -> Result<payload::Timeline, SyndApiError> {
    const INITIAL_NAME: &str = "all";
    if let Some(timeline) = api.list_timelines().await?.into_iter().next() {
        return Ok(timeline);
    }
    let attrs = payload::TimelineAttrs {
        name: INITIAL_NAME.into(),
        filter: payload::TimelineFilter::match_all(),
    };
    match api
        .create_timeline(payload::CreateTimelineInput {
            name: attrs.name.clone(),
            filter_expression: attrs.filter.expression().clone(),
        })
        .await
    {
        Ok(created) => Ok(payload::Timeline::new_unchecked(
            created.timeline_id,
            attrs,
            0,
        )),
        Err(error) => {
            // Another client can create the initial timeline between the list and the mutation.
            if let Ok(timelines) = api.list_timelines().await
                && let Some(timeline) = timelines
                    .into_iter()
                    .find(|timeline| timeline.attrs().name.as_str() == INITIAL_NAME)
            {
                return Ok(timeline);
            }
            Err(error)
        }
    }
}

fn emit_feed_event(context: &RequestContext, event: FeedRequestEvent) {
    let _ = context.emit(|request_id| Event::Feeds(FeedsEvent::Request { request_id, event }));
}

// Request futures are polled on the input loop. Parse each page's HTML off that loop.
async fn generate_previews<T: Send + 'static, U: Send + 'static>(
    items: Vec<T>,
    preview: fn(T) -> U,
) -> Result<Vec<U>, RequestError> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    spawn_blocking(move || items.into_iter().map(preview).collect())
        .await
        .map_err(RequestError::TimelinePreview)
}

#[cfg(all(test, feature = "integration"))]
mod tests {
    use super::*;
    use crate::application::outbound::feed::{MockFeedApi, MockFeedApiResponse};

    #[tokio::test]
    async fn concurrent_first_open_recovers_the_id_of_all() {
        let all_id = payload::TimelineId::generate();
        let duplicate = serde_json::from_value(serde_json::json!({
            "message": "timeline name already exists for this subscriber: all"
        }))
        .unwrap();
        let api = MockFeedApi::new([
            MockFeedApiResponse::Timelines(Ok(vec![])),
            MockFeedApiResponse::CreateTimeline(
                "all".into(),
                Err(SyndApiError::Graphql {
                    errors: vec![duplicate],
                }),
            ),
            MockFeedApiResponse::Timelines(Ok(vec![
                payload::Timeline::new_unchecked(
                    payload::TimelineId::generate(),
                    payload::TimelineAttrs {
                        name: "Tech".into(),
                        filter: payload::TimelineFilter::match_all(),
                    },
                    17,
                ),
                payload::Timeline::new_unchecked(
                    all_id,
                    payload::TimelineAttrs {
                        name: "all".into(),
                        filter: payload::TimelineFilter::match_all(),
                    },
                    23,
                ),
            ])),
        ]);
        let timeline = initial_timeline(&api).await.unwrap();
        assert_eq!((timeline.id(), timeline.last_seq()), (all_id, 23));
    }
}
