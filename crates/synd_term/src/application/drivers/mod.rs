use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use futures_util::Stream;
use synd_html::HtmlConverter;
use tuiframework::{Driver, DriverContext, driver::DriverMessage};

use crate::{
    application::{Cache, FeedApiRef, RequestKind, outbound::gh::GhClient},
    event::{Event, FeedsEvent},
    external_tools::ExternalTools,
    operation::Operation,
};

mod feed;
mod feed_event_watcher;
mod gh;
mod interaction;
mod reader;
mod request;

use feed::FeedDriver;
use gh::GhDriver;
use interaction::InteractionDriver;
use reader::ReaderDriver;
use request::{RequestContext, RequestFuture};

/// Owns external ports, request execution, and long-lived event sources.
pub(super) struct Drivers {
    pub(super) cache: Cache,
    feed: FeedDriver,
    gh: GhDriver,
    interaction: InteractionDriver,
    reader: ReaderDriver,
}

pub(super) struct DriverParts {
    pub(super) feed_api: FeedApiRef,
    pub(super) gh_client: Option<GhClient>,
    pub(super) cache: Cache,
    pub(super) external_tools: Box<dyn ExternalTools>,
    pub(super) html_converter: Arc<dyn HtmlConverter>,
}

impl Drivers {
    pub(super) fn new(parts: DriverParts) -> Self {
        let DriverParts {
            feed_api,
            gh_client,
            cache,
            external_tools,
            html_converter,
        } = parts;
        let feed = FeedDriver::new(feed_api);
        let gh = GhDriver::new(gh_client);
        let interaction = InteractionDriver::new(external_tools);

        Self {
            cache,
            feed,
            gh,
            interaction,
            reader: ReaderDriver::new(html_converter),
        }
    }
}

impl Driver for Drivers {
    type Operation = Operation;
    type Event = Event;

    fn shutdown(&mut self) {
        self.feed.watcher.stop();
    }
    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<DriverMessage<Event, Operation>> {
        if let Poll::Ready(Some(event)) = Pin::new(&mut self.feed.watcher).poll_next(cx) {
            return Poll::Ready(DriverMessage::Event(Event::Feeds(FeedsEvent::Push {
                event,
            })));
        }
        Poll::Pending
    }
    fn dispatch(&mut self, operation: Operation, context: &mut DriverContext<Event>) {
        match operation {
            Operation::SubscribeFeed { input } => {
                Self::register_request(context, |cx| self.feed.subscribe_feed(cx, input));
            }
            Operation::UnsubscribeFeed {
                subscription_id,
                url,
            } => {
                Self::register_request(context, |cx| {
                    self.feed.unsubscribe_feed(cx, subscription_id, url)
                });
            }
            Operation::GetSubscription {
                request_id,
                subscription_id,
            } => {
                Self::register_request(context, |cx| {
                    self.feed.get_subscription(cx, request_id, subscription_id)
                });
            }
            Operation::ListSubscriptions {
                generation,
                populate,
                after,
                first,
            } => {
                Self::register_request(context, |cx| {
                    self.feed
                        .list_subscriptions(cx, generation, populate, after, first)
                });
            }
            Operation::OpenInitialTimeline => {
                Self::register_request(context, |cx| self.feed.open_initial_timeline(cx));
            }
            Operation::FetchTimelineWindow { timeline_id, limit } => {
                Self::register_request(context, |cx| {
                    self.feed.fetch_timeline_window(cx, timeline_id, limit)
                });
            }
            Operation::CatchUpTimeline { timeline_id, since } => {
                Self::register_request(context, |cx| {
                    self.feed.catch_up_timeline(cx, timeline_id, since)
                });
            }
            Operation::WatchFeedEvents => self.feed.watch_events(),
            Operation::FetchGhNotifications {
                generation,
                populate,
                params,
            } => {
                Self::register_request(context, |cx| {
                    self.gh
                        .fetch_notifications(cx, generation, populate, params)
                });
            }
            Operation::FetchGhDetail { generation, detail } => {
                Self::register_request(context, |cx| self.gh.fetch_detail(cx, generation, detail));
            }
            Operation::MarkGhNotificationAsDone { id } => {
                Self::register_request(context, |cx| self.gh.mark_notification_as_done(cx, id));
            }
            Operation::UnsubscribeGhThread { id } => {
                Self::register_request(context, |cx| self.gh.unsubscribe_thread(cx, id));
            }
            Operation::OpenBrowser { url } => {
                if let Some(event) = self.interaction.open_browser(url) {
                    context.emit(event);
                }
            }
            Operation::FetchArticle { generation, url } => {
                Self::register_request(context, |cx| self.reader.fetch(cx, generation, url));
            }
            Operation::OpenTextBrowser { url } => {
                if let Some(event) = self.interaction.open_text_browser(url) {
                    context.emit(event);
                }
            }
            Operation::ForceRedrawTerminal => context.force_redraw(),
        }
    }
}

impl Drivers {
    fn register_request<F>(context: &mut DriverContext<Event>, make_request: F)
    where
        F: FnOnce(RequestContext) -> (RequestKind, RequestFuture),
    {
        context.request(|cx| {
            let request_id = cx.id();
            let (kind, request) = make_request(cx);
            let started = Event::RequestEmitted {
                request_id,
                kind: kind.clone(),
            };
            (started, async move {
                Event::RequestCompleted {
                    request_id,
                    kind,
                    result: request.await,
                }
            })
        });
    }
}
