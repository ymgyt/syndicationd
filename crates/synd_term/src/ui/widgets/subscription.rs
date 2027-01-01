use std::{borrow::Cow, ops::ControlFlow};

use client::{
    FeedUrl,
    payload::{self, SubscriptionConnection},
};
use domain::legacy::{Category, Requirement};
use feed::types::{FeedType, SubscriptionLabels};
use indexmap::IndexMap;
use itertools::Itertools;
use ratatui::{
    prelude::{Buffer, Constraint, Layout, Rect},
    style::{Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Cell, Padding, Row, Table as RatatuiTable, Widget},
};

use crate::{
    application::Populate,
    command::ListCommand,
    types::{Feed, Time, TimeExt, display_date},
    ui::{
        self, Context, icon,
        widgets::{
            collections::FilterableVec,
            filter::FeedFilterer,
            scrollbar::Scrollbar,
            table::{self, Table},
        },
    },
};

pub struct SubscriptionWidget {
    feeds: FilterableVec<Subscription, FeedFilterer>,
}

/// A row in Feeds, including requests awaiting the first crawl.
#[derive(Debug, Clone)]
pub(super) enum Subscription {
    Requested(PendingSubscription),
    Subscribed(Feed),
}

/// The accepted request and its progress before feed details are available.
#[derive(Debug, Clone)]
pub(super) struct PendingSubscription {
    request_id: payload::SubscriptionRequestId,
    pub(super) url: FeedUrl,
    requested_at: Time,
    labels: SubscriptionLabels,
    #[expect(
        dead_code,
        reason = "Retain the requested policy until subscription details arrive"
    )]
    crawl_policy: Option<payload::CrawlPolicyInput>,
    initial_crawl: InitialCrawlState,
}

#[derive(Debug, Clone, Copy)]
enum InitialCrawlState {
    Awaiting,
    Queued,
}

impl Subscription {
    fn url(&self) -> &FeedUrl {
        match self {
            Self::Requested(request) => &request.url,
            Self::Subscribed(feed) => &feed.url,
        }
    }

    fn labels(&self) -> &SubscriptionLabels {
        match self {
            Self::Requested(request) => &request.labels,
            Self::Subscribed(feed) => &feed.labels,
        }
    }

    pub(super) fn requirement(&self) -> Requirement {
        self.labels()
            .requirement()
            .unwrap_or(ui::DEFAULT_REQUIREMENT)
    }

    pub(super) fn category(&self) -> Category<'static> {
        self.labels()
            .category()
            .unwrap_or_else(|| ui::default_category().clone())
    }
}

impl From<payload::SubscriptionPayload> for Subscription {
    fn from(subscription: payload::SubscriptionPayload) -> Self {
        Self::Subscribed(subscription.into())
    }
}

impl SubscriptionWidget {
    pub(crate) fn new() -> Self {
        Self {
            feeds: FilterableVec::new(),
        }
    }

    pub(crate) fn has_subscription(&self) -> bool {
        !self.feeds.is_empty()
    }

    pub(crate) fn is_already_subscribed(&self, url: &FeedUrl) -> bool {
        self.feeds
            .as_unfiltered_slice()
            .iter()
            .any(|feed| feed.url() == url)
    }

    pub(crate) fn selected_feed(&self) -> Option<&Feed> {
        match self.feeds.selected()? {
            Subscription::Requested(_) => None,
            Subscription::Subscribed(feed) => Some(feed),
        }
    }

    pub(crate) fn add_request(
        &mut self,
        input: &payload::SubscribeFeedInput,
        request_id: payload::SubscriptionRequestId,
        requested_at: Time,
    ) {
        if self.is_already_subscribed(&input.url) {
            return;
        }

        let request = PendingSubscription {
            request_id,
            url: input.url.clone(),
            requested_at,
            labels: input.labels.clone(),
            crawl_policy: input.crawl_policy.clone(),
            initial_crawl: InitialCrawlState::Awaiting,
        };
        let visible = self.feeds.len();
        self.feeds.prepend(Subscription::Requested(request));
        if self.feeds.len() > visible {
            self.feeds.apply_list(ListCommand::First);
        }
    }

    pub(crate) fn mark_crawl_queued(&mut self, url: &FeedUrl) {
        self.feeds.with_mut(|row| match row {
            Subscription::Requested(request) if &request.url == url => {
                request.initial_crawl = InitialCrawlState::Queued;
                ControlFlow::Break(())
            }
            _ => ControlFlow::Continue(()),
        });
    }

    pub(crate) fn upsert_subscribed_feed(
        &mut self,
        request_id: payload::SubscriptionRequestId,
        payload: payload::SubscriptionPayload,
    ) {
        self.feeds.update_items(|rows| {
            let existing = rows.iter_mut().find(|row| match row {
                Subscription::Requested(request) => request.request_id == request_id,
                Subscription::Subscribed(feed) => feed.subscription_id == payload.subscription.id,
            });
            if let Some(row) = existing {
                *row = Subscription::from(payload);
            } else if !rows.iter().any(|row| row.url() == &payload.feed.url) {
                // The notification can arrive before the subscribe response.
                rows.insert(0, Subscription::from(payload));
            }
        });
    }

    pub(crate) fn update_subscription(
        &mut self,
        populate: Populate,
        subscriptions: SubscriptionConnection,
    ) {
        let mut page: IndexMap<_, _> = subscriptions
            .nodes
            .into_iter()
            .map(|subscription| (subscription.feed.url.clone(), subscription))
            .collect();
        self.feeds.update_items(|rows| {
            // The subscription list only includes established subscriptions.
            if populate == Populate::Replace {
                rows.retain(|row| matches!(row, Subscription::Requested(_)));
            }
            for row in rows.iter_mut() {
                if let Some(feed) = page.shift_remove(row.url()) {
                    *row = Subscription::from(feed);
                }
            }
            rows.extend(page.into_values().map(Subscription::from));
        });
    }

    pub(crate) fn update_filterer(&mut self, filterer: FeedFilterer) {
        self.feeds.update_filter(filterer);
    }

    pub(crate) fn remove_subscription(&mut self, id: payload::SubscriptionId) {
        self.feeds.retain(|row| match row {
            Subscription::Requested(_) => true,
            Subscription::Subscribed(feed) => feed.subscription_id != id,
        });
    }

    pub(crate) fn remove_unsubscribed_feed(&mut self, url: &FeedUrl) {
        self.feeds.retain(|feed| feed.url() != url);
    }

    pub(crate) fn apply_list(&mut self, command: ListCommand) {
        self.feeds.apply_list(command);
    }
}

impl SubscriptionWidget {
    pub fn render(&self, area: Rect, buf: &mut Buffer, cx: &Context<'_>) {
        let vertical = Layout::vertical([Constraint::Fill(2), Constraint::Fill(1)]);
        let [feeds_area, feed_detail_area] = vertical.areas(area);

        self.render_feeds(feeds_area, buf, cx);
        self.render_feed_detail(feed_detail_area, buf, cx);
    }

    fn render_feeds(&self, area: Rect, buf: &mut Buffer, cx: &Context<'_>) {
        let feeds_area = Table::inner_area(area);

        let (header, widths, rows) = self.feed_rows(cx);

        Table::builder()
            .header(header)
            .widths(widths)
            .rows(rows)
            .selected_idx(self.feeds.selected_index())
            .build(cx)
            .render(feeds_area, buf);

        let header_rows = 2;
        #[allow(clippy::cast_possible_truncation)]
        let scrollbar_area = Rect {
            y: area.y + header_rows,
            height: area
                .height
                .saturating_sub(header_rows)
                .min(self.feeds.len() as u16),
            ..area
        };

        Scrollbar {
            content_length: self.feeds.len(),
            position: self.feeds.selected_index(),
        }
        .render(scrollbar_area, buf, cx);
    }

    fn feed_rows<'a>(
        &'a self,
        cx: &'a Context<'_>,
    ) -> (
        Row<'a>,
        impl IntoIterator<Item = Constraint>,
        impl IntoIterator<Item = Row<'a>>,
    ) {
        let (n, m) = {
            if self.feeds.is_empty() {
                (Cow::Borrowed("-"), Cow::Borrowed("-"))
            } else {
                (
                    Cow::Owned((self.feeds.selected_index() + 1).to_string()),
                    Cow::Owned(self.feeds.len().to_string()),
                )
            }
        };
        let header = Row::new([
            Cell::from(format!("Feed {n}/{m}")),
            Cell::from("URL"),
            Cell::from("Poll"),
            Cell::from(Line::from("Updated").right_aligned()),
        ]);

        let constraints = [
            Constraint::Fill(1),
            Constraint::Fill(1),
            Constraint::Length(9),
            table::RELATIVE_TIME_WIDTH,
        ];

        let row = |(subscription, selected): (&'a Subscription, bool)| {
            let (title, url, poll, updated) = match subscription {
                Subscription::Requested(request) => (
                    ui::UNKNOWN_SYMBOL,
                    request.url.as_str(),
                    match request.initial_crawl {
                        InitialCrawlState::Awaiting => "Requested",
                        InitialCrawlState::Queued => "Queued",
                    },
                    None,
                ),
                Subscription::Subscribed(feed) => (
                    feed.title.as_deref().unwrap_or(ui::UNKNOWN_SYMBOL),
                    feed.website_url
                        .as_deref()
                        .unwrap_or(ui::UNKNOWN_SYMBOL)
                        .trim_start_matches("http://")
                        .trim_start_matches("https://")
                        .trim_end_matches('/'),
                    ui::UNKNOWN_SYMBOL,
                    feed.updated_at(),
                ),
            };
            let category = subscription.category();
            let icon = cx
                .categories
                .icon(&category)
                .unwrap_or_else(|| ui::default_icon());

            Row::new([
                table::title_cell(
                    Span::from(icon.symbol()).fg(icon.color().unwrap_or(cx.theme.default_icon_fg)),
                    title,
                    selected,
                    cx,
                ),
                Cell::from(url),
                Cell::from(poll),
                table::relative_time_cell(updated.as_ref(), cx.now),
            ])
        };

        (
            header,
            constraints,
            self.feeds.iter_with_selection().map(row),
        )
    }

    fn render_request_detail(
        request: &PendingSubscription,
        area: Rect,
        buf: &mut Buffer,
        cx: &Context<'_>,
    ) {
        let rows = [
            Row::new([
                Cell::new(Span::from("Src").bold()),
                Cell::new(request.url.as_str()),
            ]),
            Row::new([
                Cell::new(Span::from("Requested").bold()),
                Cell::new(request.requested_at.local_ymd_hm()),
            ]),
            Row::new([
                Cell::new(Span::from("Labels").bold()),
                Cell::new(serde_json::to_string(&request.labels).unwrap_or_default()),
            ]),
        ];
        RatatuiTable::new(rows, [Constraint::Length(11), Constraint::Fill(1)])
            .style(cx.theme.subscription.background)
            .render(area, buf);
    }

    #[allow(clippy::too_many_lines)]
    fn render_feed_detail(&self, area: Rect, buf: &mut Buffer, cx: &Context<'_>) {
        let block = Block::new()
            .padding(Padding {
                left: 2,
                right: 1,
                top: 0,
                bottom: 0,
            })
            .borders(Borders::TOP)
            .border_type(BorderType::Plain);

        let inner = block.inner(area);
        Widget::render(block, area, buf);

        let Some(subscription) = self.feeds.selected() else {
            return;
        };
        let feed = match subscription {
            Subscription::Requested(request) => {
                Self::render_request_detail(request, inner, buf, cx);
                return;
            }
            Subscription::Subscribed(feed) => feed,
        };

        let vertical = Layout::vertical([Constraint::Length(5), Constraint::Min(0)]);
        let [meta_area, entries_area] = vertical.areas(inner);
        let entries_area = Block::new().padding(Padding::top(1)).inner(entries_area);

        let meta_widths = [
            Constraint::Length(13),
            Constraint::Fill(1),
            Constraint::Fill(2),
        ];

        let meta_rows = vec![
            Row::new([
                Cell::new(Span::styled(
                    "󰚼 Authors",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::new(Span::from(if feed.authors.is_empty() {
                    Cow::Borrowed(ui::UNKNOWN_SYMBOL)
                } else {
                    Cow::Owned(feed.authors.iter().join(", "))
                })),
                Cell::new(Line::from(vec![
                    Span::styled("󰗀 Src  ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::from(feed.url.as_str()),
                ])),
            ]),
            Row::new([
                Cell::new(Span::styled(
                    " Generator",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::new(Span::from(
                    feed.generator.as_deref().unwrap_or(ui::UNKNOWN_SYMBOL),
                )),
                Cell::new(Line::from(vec![
                    Span::styled("󰈙 Type ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::from(match feed.feed_type {
                        Some(FeedType::RSS0) => "RSS 0",
                        Some(FeedType::RSS1) => "RSS 1",
                        Some(FeedType::RSS2) => "RSS 2",
                        Some(FeedType::Atom) => "Atom",
                        Some(FeedType::JSON) => "JSON Feed",
                        None => ui::UNKNOWN_SYMBOL,
                    }),
                ])),
            ]),
            Row::new([
                Cell::new(Span::styled(
                    " Category",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::new(Span::from(feed.category().into_inner())),
                Cell::new(Line::from(vec![
                    Span::styled(" Req  ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::from(feed.requirement().to_string()),
                ])),
            ]),
            Row::new([
                Cell::new(Span::from(concat!(icon!(calendar), " Updated")).bold()),
                Cell::new(
                    feed.updated_at()
                        .as_ref()
                        .map_or_else(|| ui::UNKNOWN_SYMBOL.to_owned(), TimeExt::local_ymd_hm),
                )
                .column_span(2),
            ]),
            Row::new([
                Cell::new(Span::from(concat!(icon!(summary), " Description")).bold()),
                Cell::new(feed.description.as_deref().unwrap_or(ui::UNKNOWN_SYMBOL)).column_span(2),
            ]),
        ];

        let table = RatatuiTable::new(meta_rows, meta_widths)
            .column_spacing(1)
            .style(cx.theme.subscription.background);
        Widget::render(table, meta_area, buf);

        let rows = feed.entries.iter().map(|preview| {
            let title = preview
                .title()
                .map_or(ui::UNKNOWN_SYMBOL, |title| title.as_str());
            let excerpt = preview
                .body()
                .excerpt
                .as_deref()
                .unwrap_or(ui::UNKNOWN_SYMBOL);

            Row::new([
                Cell::new(Span::from(title)),
                Cell::new(Span::from(excerpt)),
                table::date_cell(display_date(preview).as_ref()),
            ])
        });

        let header = Row::new([
            Cell::new(Span::from("Entry")),
            Cell::new(Span::from("Excerpt")),
            Cell::new(Line::from("Date").right_aligned()),
        ]);

        let table = RatatuiTable::new(
            rows,
            [Constraint::Fill(1), Constraint::Fill(2), table::DATE_WIDTH],
        )
        .header(header.style(cx.theme.subscription.header))
        .column_spacing(1)
        .style(cx.theme.subscription.background);

        Widget::render(table, entries_area, buf);
    }
}

#[cfg(test)]
pub(super) fn test_feed(url: &str) -> Feed {
    let mut labels = SubscriptionLabels::default();
    labels.set_requirement(Requirement::May);
    Feed {
        subscription_id: payload::SubscriptionId::generate(),
        url: FeedUrl::parse(url).unwrap(),
        labels,
        crawl_policy: payload::CrawlPolicy {
            polling: payload::PollingPolicy::Never,
        },
        feed_type: None,
        title: None,
        updated: None,
        links: vec![],
        website_url: None,
        description: None,
        generator: None,
        entries: vec![],
        authors: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(url: &str) -> Subscription {
        Subscription::Subscribed(test_feed(url))
    }

    #[test]
    fn move_last_selects_last_feed() {
        let mut subscription = SubscriptionWidget::new();
        subscription.feeds.update(
            Populate::Replace,
            vec![
                feed("https://example.com/1.xml"),
                feed("https://example.com/2.xml"),
                feed("https://example.com/3.xml"),
            ],
        );

        subscription.apply_list(ListCommand::Last);

        assert_eq!(subscription.feeds.selected_index(), 2);
        assert_eq!(
            subscription.selected_feed().map(|feed| feed.url.as_str()),
            Some("https://example.com/3.xml")
        );
    }
}
