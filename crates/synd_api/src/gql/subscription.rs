use async_graphql::{Context, ID, Result, SimpleObject, Subscription, Union};
use futures_util::{Stream, StreamExt as _, stream};
use synd_feed::types::FeedUrl;
use synd_registry::api::{ApiEvent, ApiEventRecvError, ApiEventSubscriber, ApiTimelineChanged};

use crate::gql::{registry, scalar, subscriber_id};

pub(crate) struct RegistrySubscription;

#[derive(Union)]
enum FeedEvent {
    FeedEventsReady(FeedEventsReady),
    TimelineChanged(TimelineChanged),
}

/// The subscriber's event receiver is registered. Changes missed before this point can now be read.
#[derive(SimpleObject)]
struct FeedEventsReady {
    subscriber_id: ID,
}

#[derive(SimpleObject)]
struct TimelineChanged {
    changed_at: scalar::Rfc3339Time,
    affected_feeds: Option<Vec<FeedUrl>>,
    /// Timelines to sync. Older journal events did not record their IDs.
    affected_timeline_ids: Option<Vec<ID>>,
}

impl From<ApiTimelineChanged> for TimelineChanged {
    fn from(value: ApiTimelineChanged) -> Self {
        let affected_feeds = (!value.affected_feeds.is_empty()).then_some(value.affected_feeds);
        Self {
            changed_at: value.changed_at.into(),
            affected_feeds,
            affected_timeline_ids: (!value.affected_timeline_ids.is_empty()).then(|| {
                value
                    .affected_timeline_ids
                    .into_iter()
                    .map(|id| ID(id.to_string()))
                    .collect()
            }),
        }
    }
}

#[Subscription]
impl RegistrySubscription {
    // async-graphql requires subscription stream resolvers to be async.
    #[allow(clippy::unused_async)]
    async fn feed_events(
        &self,
        cx: &Context<'_>,
        #[graphql(default)] include_ready: bool,
    ) -> Result<impl Stream<Item = Result<FeedEvent>>> {
        let id = subscriber_id(cx);
        let ready = include_ready.then(|| {
            FeedEvent::FeedEventsReady(FeedEventsReady {
                subscriber_id: ID(id.as_str().to_owned()),
            })
        });
        let subscriber = registry(cx).subscribe_events(id);

        let events = stream::unfold(subscriber, move |mut subscriber| async move {
            match FeedEvent::recv(&mut subscriber).await {
                Ok(event) => Some((Ok(event), subscriber)),
                Err(ApiEventRecvError::Lagged(skipped)) if include_ready => {
                    // Completing the watch lets the client reconnect and catch up from its last seq.
                    tracing::warn!(skipped, "closing lagged feed event stream");
                    None
                }
                Err(ApiEventRecvError::Lagged(skipped)) => Some((
                    Err(async_graphql::Error::new(format!(
                        "feed event stream lagged by {skipped} messages"
                    ))),
                    subscriber,
                )),
                Err(ApiEventRecvError::Closed) => None,
            }
        });
        Ok(stream::iter(ready.map(Ok)).chain(events))
    }
}

impl FeedEvent {
    async fn recv(subscriber: &mut ApiEventSubscriber) -> Result<Self, ApiEventRecvError> {
        loop {
            match subscriber.recv().await? {
                ApiEvent::TimelineChanged(event) => return Ok(Self::TimelineChanged(event.into())),
                ApiEvent::SubscriptionStateChanged(_) | ApiEvent::CrawlJobQueued(_) => {}
            }
        }
    }
}
