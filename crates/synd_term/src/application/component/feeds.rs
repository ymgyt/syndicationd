use synd_client::{FeedUrl, payload};
use tuiframework::Component;

use super::{Components, RenderContext, parse_website_url};
use crate::{
    application::{
        Generation, Populate, RequestError, RequestKind, effects::Effects,
        request::synd_api_error_message,
    },
    command::{Command, FeedsCommand, SubscriptionMode, UnsubscribeTarget},
    event::{Event, EventKind, FeedRequestEvent, FeedsEvent},
    keymap::Layer,
    matcher::Matcher,
    operation::Operation,
    ui::widgets::{subscription::SubscriptionWidget, tabs::Tab},
};

/// The list of subscribed feeds and its paginated fetch.
pub(in crate::application) struct FeedsComponent {
    subscription: SubscriptionWidget,
    matcher: Matcher,
    subscription_generation: Generation,
    page_size: i64,
}

impl FeedsComponent {
    pub(super) fn new(page_size: i64) -> Self {
        Self {
            subscription: SubscriptionWidget::new(),
            matcher: Matcher::new(),
            subscription_generation: Generation::default(),
            page_size,
        }
    }

    pub(in crate::application) fn is_already_subscribed(&self, url: &FeedUrl) -> bool {
        self.subscription.is_already_subscribed(url)
    }

    fn open_selected_feed(&self) -> Option<Operation> {
        let website = self.subscription.selected_feed()?.website_url.as_deref()?;
        let url = parse_website_url(website, "feed")?;
        Some(Operation::OpenBrowser { url })
    }

    pub(in crate::application) fn reload_subscription(&mut self) -> Operation {
        self.subscription_generation.advance();
        Operation::ListSubscriptions {
            generation: self.subscription_generation,
            populate: Populate::Replace,
            after: None,
            first: self.page_size,
        }
    }

    fn apply_feed_request(&mut self, event: &FeedRequestEvent, effects: &mut Effects) {
        match event {
            FeedRequestEvent::SubscribeFeedCompleted { input, outcome } => match outcome {
                payload::SubscribeOutcome::Requested {
                    request_id,
                    requested_at,
                } => {
                    self.subscription
                        .add_request(input, *request_id, *requested_at);
                }
                payload::SubscribeOutcome::Changed
                | payload::SubscribeOutcome::Unchanged
                | payload::SubscribeOutcome::Other(_) => {
                    effects.operation(self.reload_subscription());
                }
            },
            FeedRequestEvent::SubscriptionFetched { request_id, feed } => {
                self.subscription
                    .upsert_subscribed_feed(*request_id, feed.as_ref().clone());
            }
            FeedRequestEvent::SubscriptionsFetched {
                generation,
                populate,
                subscription,
            } if *generation == self.subscription_generation => {
                let next = match &subscription.page_info {
                    payload::PageInfo::Complete { .. } => None,
                    payload::PageInfo::More { next_cursor } => Some(Operation::ListSubscriptions {
                        generation: *generation,
                        populate: Populate::Append,
                        after: Some(next_cursor.clone()),
                        first: subscription.nodes.len().try_into().unwrap_or(0),
                    }),
                };
                self.subscription
                    .update_subscription(*populate, subscription.clone());
                effects.operations(next);
            }
            FeedRequestEvent::FeedUnsubscribed { url } => {
                self.subscription.remove_unsubscribed_feed(url);
            }
            _ => {}
        }
    }
}

impl Component<Components> for FeedsComponent {
    fn apply_command(&mut self, command: Command, effects: &mut Effects) {
        match command {
            Command::List(action) => self.subscription.apply_list(action),
            Command::Feeds(FeedsCommand::PromptFeedEdition) => {
                if let Some(feed) = self.subscription.selected_feed() {
                    effects.emit(Event::SubscriptionEditRequested {
                        url: feed.url.clone(),
                        polling: feed.crawl_policy.polling.clone(),
                        labels: feed.labels.clone(),
                    });
                }
            }
            Command::Feeds(FeedsCommand::PromptFeedUnsubscription) => {
                let Some(feed) = self.subscription.selected_feed() else {
                    return;
                };
                effects.emit(Event::UnsubscriptionRequested(UnsubscribeTarget {
                    subscription_id: feed.subscription_id,
                    url: feed.url.clone(),
                    title: feed.title.clone(),
                }));
            }
            Command::Feeds(FeedsCommand::ReloadSubscription) => {
                effects.operation(self.reload_subscription());
            }
            Command::Feeds(FeedsCommand::OpenFeed) => effects.operations(self.open_selected_feed()),
            _ => {}
        }
    }

    fn subscribes(&self, event: &Event) -> bool {
        [
            EventKind::SubscriptionSubmitted,
            EventKind::ApiAccessReady,
            EventKind::TabChanged,
            EventKind::FeedFilterChanged,
            EventKind::Feeds,
            EventKind::RequestCompleted,
        ]
        .contains(&EventKind::from(event))
    }

    fn apply_event(&mut self, event: &Event, effects: &mut Effects) {
        match event {
            Event::SubscriptionSubmitted { input, mode } => {
                if *mode == SubscriptionMode::Create && self.is_already_subscribed(&input.url) {
                    effects.emit(Event::SubscriptionDuplicate);
                } else {
                    effects.operation(Operation::SubscribeFeed {
                        input: input.clone(),
                    });
                }
            }
            Event::ApiAccessReady => {
                effects.operation(Operation::WatchFeedEvents);
                effects.operation(self.reload_subscription());
            }
            Event::TabChanged(Tab::Feeds) if !self.subscription.has_subscription() => {
                effects.operation(self.reload_subscription());
            }
            Event::FeedFilterChanged {
                requirement,
                criteria,
            } => {
                self.subscription
                    .update_filterer(criteria.feed_filterer(*requirement, &mut self.matcher));
            }
            Event::Feeds(FeedsEvent::Push {
                event: synd_client::Event::CrawlJobQueued { feed_url },
            }) => self.subscription.mark_crawl_queued(feed_url),
            Event::Feeds(FeedsEvent::Push {
                event: synd_client::Event::SubscriptionStateChanged(change),
            }) => match change.state {
                payload::SubscriptionState::Subscribed { request_id, .. } => {
                    effects.operation(Operation::GetSubscription {
                        request_id,
                        subscription_id: change.subscription_id,
                    });
                }
                payload::SubscriptionState::Unsubscribed => {
                    self.subscription
                        .remove_subscription(change.subscription_id);
                }
            },
            Event::Feeds(FeedsEvent::Request { event, .. }) => {
                self.apply_feed_request(event, effects);
            }
            Event::RequestCompleted {
                kind: kind @ RequestKind::GetSubscription,
                result: Err(RequestError::SyndApi(error)),
                ..
            } => {
                effects.emit(Event::request_failed(kind, synd_api_error_message(error)));
            }
            Event::RequestCompleted {
                kind: kind @ RequestKind::ListSubscriptions { generation },
                result: Err(RequestError::SyndApi(error)),
                ..
            } if *generation == self.subscription_generation => {
                effects.emit(Event::request_failed(kind, synd_api_error_message(error)));
            }
            _ => {}
        }
    }

    fn key_layers(&self) -> &[Layer] {
        &[Layer::List, Layer::Feeds]
    }

    fn render(&self, frame: &mut ratatui::Frame<'_>, cx: &RenderContext<'_>) {
        self.subscription
            .render(cx.frame.content, frame.buffer_mut(), &cx.ui);
    }
}
