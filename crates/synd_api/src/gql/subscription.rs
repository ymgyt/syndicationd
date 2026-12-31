use async_graphql::{Context, ID, Object, Result, SimpleObject, Subscription, Union};
use futures_util::{Stream, StreamExt as _, stream};
use synd_domain::{
    event::{self, CrawlJobQueued, TimelineChanged},
    feed::FeedUrl,
};
use synd_feed::types::Time;
use synd_protocol::event::EventsReady;
use synd_registry::journal::publish::ApiEventRecvError;

use crate::gql::{adaptor::Gql, local_subscriber_id, registry};

pub(crate) struct SubscriptionRoot;

#[derive(Union)]
enum Event {
    EventsReady(Gql<EventsReady>),
    TimelineChanged(Gql<TimelineChanged>),
    SubscriptionStateChanged(SubscriptionStateChanged),
    CrawlJobQueued(Gql<CrawlJobQueued>),
}

impl From<event::Event> for Event {
    fn from(event: event::Event) -> Self {
        match event {
            event::Event::TimelineChanged(event) => Self::TimelineChanged(Gql(event)),
            event::Event::SubscriptionStateChanged(event) => {
                Self::SubscriptionStateChanged(event.into())
            }
            event::Event::CrawlJobQueued(event) => Self::CrawlJobQueued(Gql(event)),
        }
    }
}

#[derive(SimpleObject)]
struct SubscriptionStateChanged {
    feed_url: Gql<FeedUrl>,
    state: SubscriptionState,
}

impl From<event::SubscriptionStateChanged> for SubscriptionStateChanged {
    fn from(event: event::SubscriptionStateChanged) -> Self {
        Self {
            feed_url: Gql(event.feed_url),
            state: event.state.into(),
        }
    }
}

#[derive(Union)]
enum SubscriptionState {
    Subscribed(Subscribed),
}

impl From<event::SubscriptionState> for SubscriptionState {
    fn from(state: event::SubscriptionState) -> Self {
        match state {
            event::SubscriptionState::Subscribed {
                subscription_id,
                feed_id,
                subscribed_at,
            } => Self::Subscribed(Subscribed {
                subscription_id: ID(subscription_id.to_string()),
                feed_id: ID(feed_id.to_string()),
                subscribed_at: Gql(subscribed_at),
            }),
        }
    }
}

#[derive(SimpleObject)]
struct Subscribed {
    subscription_id: ID,
    feed_id: ID,
    #[expect(
        clippy::struct_field_names,
        reason = "Keep the GraphQL field subscribedAt"
    )]
    subscribed_at: Gql<Time>,
}

/// A crawl was queued for this URL. All subscribers receive this event.
#[Object(name = "CrawlJobQueued")]
impl Gql<CrawlJobQueued> {
    async fn feed_url(&self) -> Gql<FeedUrl> {
        Gql(self.0.feed_url.clone())
    }
}

/// The subscriber's event receiver is registered. Changes missed before this point can now be read.
#[Object(name = "EventsReady")]
impl Gql<EventsReady> {
    async fn subscriber_id(&self) -> ID {
        ID(self.0.subscriber_id.clone())
    }
}

#[Object(name = "TimelineChanged")]
impl Gql<TimelineChanged> {
    async fn changed_at(&self) -> Gql<Time> {
        Gql(self.0.changed_at)
    }

    /// Timelines to sync. Older journal events did not record their IDs.
    async fn affected_timeline_ids(&self) -> Option<Vec<ID>> {
        let ids = &self.0.affected_timeline_ids;
        (!ids.is_empty()).then(|| ids.iter().map(|id| ID(id.to_string())).collect())
    }
}

#[Subscription]
impl SubscriptionRoot {
    // async-graphql requires subscription stream resolvers to be async.
    #[allow(clippy::unused_async)]
    async fn feed_events(
        &self,
        cx: &Context<'_>,
        #[graphql(default)] include_ready: bool,
    ) -> Result<impl Stream<Item = Result<Event>>> {
        let subscriber = registry(cx).subscribe_events();
        let ready = include_ready.then(|| {
            Event::EventsReady(Gql(EventsReady {
                subscriber_id: local_subscriber_id().as_str().to_owned(),
            }))
        });

        let events = stream::unfold(subscriber, move |mut subscriber| async move {
            match subscriber.recv().await {
                Ok(event) => Some((Ok(event.into()), subscriber)),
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
