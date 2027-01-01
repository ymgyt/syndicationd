use async_graphql::{Context, ID, Object, Result, Subscription, Union};
use domain::{
    event::{self, CrawlJobQueued, Subscribed, TimelineEntryChanged, Unsubscribed},
    feed::FeedUrl,
};
use futures_util::{Stream, StreamExt as _, stream};
use jiff::Timestamp;
use protocol::event::EventsReady;
use registry::journal::publish::ApiEventRecvError;

use crate::gql::{adaptor::Gql, local_subscriber_id, registry};

pub(crate) struct SubscriptionRoot;

#[derive(Union)]
enum Event {
    EventsReady(Gql<EventsReady>),
    TimelineEntryChanged(Gql<TimelineEntryChanged>),
    Subscribed(Gql<Subscribed>),
    Unsubscribed(Gql<Unsubscribed>),
    CrawlJobQueued(Gql<CrawlJobQueued>),
}

impl From<event::Event> for Event {
    fn from(event: event::Event) -> Self {
        match event {
            event::Event::TimelineEntryChanged(event) => Self::TimelineEntryChanged(Gql(event)),
            event::Event::Subscribed(event) => Self::Subscribed(Gql(event)),
            event::Event::Unsubscribed(event) => Self::Unsubscribed(Gql(event)),
            event::Event::CrawlJobQueued(event) => Self::CrawlJobQueued(Gql(event)),
        }
    }
}

#[Object(name = "Subscribed", rename_fields = "snake_case")]
impl Gql<Subscribed> {
    async fn subscription_id(&self) -> ID {
        ID(self.0.subscription_id.to_string())
    }

    async fn feed_id(&self) -> ID {
        ID(self.0.feed_id.to_string())
    }

    async fn request_id(&self) -> ID {
        ID(self.0.request_id.to_string())
    }

    async fn subscribed_at(&self) -> Gql<Timestamp> {
        Gql(self.0.subscribed_at)
    }
}

#[Object(name = "Unsubscribed", rename_fields = "snake_case")]
impl Gql<Unsubscribed> {
    async fn subscription_id(&self) -> ID {
        ID(self.0.subscription_id.to_string())
    }

    async fn feed_id(&self) -> ID {
        ID(self.0.feed_id.to_string())
    }
}

/// A crawl was queued for this URL. All subscribers receive this event.
#[Object(name = "CrawlJobQueued", rename_fields = "snake_case")]
impl Gql<CrawlJobQueued> {
    async fn feed_url(&self) -> Gql<FeedUrl> {
        Gql(self.0.feed_url.clone())
    }
}

/// The subscriber's event receiver is registered. Changes missed before this point can now be read.
#[Object(name = "EventsReady", rename_fields = "snake_case")]
impl Gql<EventsReady> {
    async fn subscriber_id(&self) -> ID {
        ID(self.0.subscriber_id.clone())
    }
}

#[Object(name = "TimelineEntryChanged", rename_fields = "snake_case")]
impl Gql<TimelineEntryChanged> {
    async fn changed_at(&self) -> Gql<Timestamp> {
        Gql(self.0.changed_at)
    }

    /// Timelines to sync. Older journal events did not record their IDs.
    async fn affected_timeline_ids(&self) -> Option<Vec<ID>> {
        let ids = &self.0.affected_timeline_ids;
        (!ids.is_empty()).then(|| ids.iter().map(|id| ID(id.to_string())).collect())
    }
}

#[Subscription(rename_fields = "snake_case", rename_args = "snake_case")]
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
