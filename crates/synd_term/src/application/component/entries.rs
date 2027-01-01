use client::{Excerpt, payload};
use itertools::Itertools;
use tracing::debug;
use tuiframework::Component;
use url::Url;

use super::{Components, RenderContext, parse_website_url};
use crate::{
    application::{RequestError, RequestKind, effects::Effects, request::synd_api_error_message},
    command::{Command, EntriesCommand},
    event::{Event, EventKind, FeedRequestEvent, FeedsEvent},
    keymap::Layer,
    matcher::Matcher,
    operation::Operation,
    types::EntryExt,
    ui::widgets::entries::EntriesWidget,
};

/// Timeline bootstrap and catch-up state.
#[derive(Debug)]
enum TimelineState {
    WaitingForApi,
    Opening,
    OpenFailed,
    WindowFailed {
        timeline_id: payload::TimelineId,
        seq: i64,
    },
    FetchingWindow {
        timeline_id: payload::TimelineId,
        seq: i64,
    },
    CatchingUp {
        timeline_id: payload::TimelineId,
        seq: i64,
        dirty: bool,
    },
    Ready {
        timeline_id: payload::TimelineId,
        seq: i64,
    },
}

impl TimelineState {
    fn timeline_id(&self) -> Option<payload::TimelineId> {
        match *self {
            Self::WindowFailed { timeline_id, .. }
            | Self::FetchingWindow { timeline_id, .. }
            | Self::CatchingUp { timeline_id, .. }
            | Self::Ready { timeline_id, .. } => Some(timeline_id),
            Self::WaitingForApi | Self::Opening | Self::OpenFailed => None,
        }
    }
}

/// The entry list and its synchronization with the open timeline.
pub(in crate::application) struct EntriesComponent {
    list: EntriesWidget,
    timeline: TimelineState,
    entries_limit: usize,
    matcher: Matcher,
}

impl EntriesComponent {
    pub(super) fn new(entries_limit: usize) -> Self {
        Self {
            list: EntriesWidget::new(),
            timeline: TimelineState::WaitingForApi,
            entries_limit,
            matcher: Matcher::new(),
        }
    }

    fn open_selected_entry(&self) -> Option<Operation> {
        Self::entry_url(self.list.selected_entry()?).map(|url| Operation::OpenBrowser { url })
    }

    fn read_selected_entry(&self, effects: &mut Effects) {
        let Some(entry) = self.list.selected_entry() else {
            return;
        };
        match Self::entry_url(entry) {
            Some(url) => effects.emit(Event::ArticleRequested(url)),
            None => effects.emit(Event::ErrorReported("This entry has no article URL".into())),
        }
    }

    fn browse_selected_entry(&self, effects: &mut Effects) {
        let Some(url) = self.list.selected_entry().and_then(Self::entry_url) else {
            return;
        };
        effects.operation(Operation::OpenTextBrowser { url });
        effects.operation(Operation::ForceRedrawTerminal);
    }

    fn entry_url(payload: &payload::EntryPayload<Excerpt>) -> Option<Url> {
        parse_website_url(payload.entry.website_url()?, "entry")
    }

    fn open_initial_timeline(&mut self) -> Operation {
        self.timeline = TimelineState::Opening;
        Operation::OpenInitialTimeline
    }

    fn fetch_timeline_window(&mut self, timeline_id: payload::TimelineId, seq: i64) -> Operation {
        self.timeline = TimelineState::FetchingWindow { timeline_id, seq };
        Operation::FetchTimelineWindow {
            timeline_id,
            limit: self.entries_limit,
        }
    }

    fn refresh_timeline(&mut self) -> Option<Operation> {
        match self.timeline {
            TimelineState::WaitingForApi
            | TimelineState::Opening
            | TimelineState::FetchingWindow { .. } => None,
            TimelineState::OpenFailed => Some(self.open_initial_timeline()),
            TimelineState::WindowFailed { timeline_id, seq } => {
                Some(self.fetch_timeline_window(timeline_id, seq))
            }
            TimelineState::CatchingUp { ref mut dirty, .. } => {
                *dirty = true;
                None
            }
            TimelineState::Ready { timeline_id, seq } => {
                Some(self.catch_up_timeline(timeline_id, seq))
            }
        }
    }

    pub(in crate::application) fn complete_timeline_window(
        &mut self,
        succeeded: bool,
    ) -> Option<Operation> {
        let TimelineState::FetchingWindow { timeline_id, seq } = self.timeline else {
            panic!("timeline window completed outside window bootstrap");
        };
        if !succeeded {
            self.timeline = TimelineState::WindowFailed { timeline_id, seq };
            return None;
        }
        Some(self.catch_up_timeline(timeline_id, seq))
    }

    fn catch_up_timeline(&mut self, timeline_id: payload::TimelineId, since: i64) -> Operation {
        self.timeline = TimelineState::CatchingUp {
            timeline_id,
            seq: since,
            dirty: false,
        };
        Operation::CatchUpTimeline { timeline_id, since }
    }

    fn apply_timeline_entry_changes(
        &mut self,
        changes: Vec<payload::TimelineEntryChange<Excerpt>>,
        seq: i64,
    ) {
        let TimelineState::CatchingUp {
            seq: current_seq, ..
        } = &mut self.timeline
        else {
            panic!("timeline entry changes received outside catch-up");
        };
        self.list.apply_changes(changes, self.entries_limit);
        *current_seq = seq;
    }

    pub(in crate::application) fn complete_timeline_catch_up(&mut self) -> Option<Operation> {
        let TimelineState::CatchingUp {
            timeline_id,
            seq,
            dirty,
        } = self.timeline
        else {
            panic!("timeline catch-up completed outside catch-up");
        };
        if dirty {
            Some(self.catch_up_timeline(timeline_id, seq))
        } else {
            self.timeline = TimelineState::Ready { timeline_id, seq };
            None
        }
    }

    #[cfg(feature = "integration")]
    pub(in crate::application) fn timeline_is_settled(&self) -> bool {
        matches!(
            self.timeline,
            TimelineState::WaitingForApi
                | TimelineState::OpenFailed
                | TimelineState::WindowFailed { .. }
                | TimelineState::Ready { .. }
        )
    }

    fn apply_feed_request(&mut self, event: &FeedRequestEvent, effects: &mut Effects) {
        match event {
            FeedRequestEvent::InitialTimelineOpened {
                timeline_id,
                last_seq,
            } => {
                effects.operation(self.fetch_timeline_window(*timeline_id, *last_seq));
                return;
            }
            FeedRequestEvent::TimelineWindowChunkFetched { entries, populate } => {
                self.list
                    .update_timeline_chunk(*populate, entries.clone(), self.entries_limit);
            }
            FeedRequestEvent::TimelineEntryChangesFetched { changes, seq } => {
                self.apply_timeline_entry_changes(changes.clone(), *seq);
            }
            FeedRequestEvent::FeedUnsubscribed { url } => {
                self.list.remove_unsubscribed_entries(url);
            }
            _ => return,
        }
        effects.emit(Event::FeedCategoriesChanged(
            self.list
                .entries()
                .map(EntryExt::category)
                .unique()
                .collect(),
        ));
    }
}

impl Component<Components> for EntriesComponent {
    fn apply_command(&mut self, command: Command, effects: &mut Effects) {
        match command {
            Command::List(action) => self.list.apply_list(action),
            Command::Entries(EntriesCommand::RefreshTimeline) => {
                effects.operations(self.refresh_timeline());
            }
            Command::Entries(EntriesCommand::ReadEntry) => self.read_selected_entry(effects),
            Command::Entries(EntriesCommand::OpenEntry) => {
                effects.operations(self.open_selected_entry());
            }
            Command::Entries(EntriesCommand::BrowseEntry) => self.browse_selected_entry(effects),
            _ => {}
        }
    }

    fn subscribes(&self, event: &Event) -> bool {
        [
            EventKind::ApiAccessReady,
            EventKind::FeedFilterChanged,
            EventKind::Feeds,
            EventKind::RequestCompleted,
        ]
        .contains(&EventKind::from(event))
    }

    fn apply_event(&mut self, event: &Event, effects: &mut Effects) {
        match event {
            Event::ApiAccessReady => effects.operation(self.open_initial_timeline()),
            Event::Feeds(FeedsEvent::Push {
                event: client::Event::EventsReady,
            }) => effects.operations(self.refresh_timeline()),
            Event::FeedFilterChanged {
                requirement,
                criteria,
            } => {
                self.list
                    .update_filterer(criteria.feed_filterer(*requirement, &mut self.matcher));
            }
            Event::Feeds(FeedsEvent::Request { event, .. }) => {
                self.apply_feed_request(event, effects);
            }
            Event::Feeds(FeedsEvent::Push {
                event: client::Event::TimelineEntryChanged(event),
            }) => {
                debug!(changed_at = %event.changed_at, affected_timeline_ids = ?event.affected_timeline_ids, "timeline entries changed");
                let ids = &event.affected_timeline_ids;
                let active = self.timeline.timeline_id();
                if ids.is_empty() || active.is_some_and(|id| !ids.contains(&id)) {
                    return;
                }
                effects.operations(self.refresh_timeline());
            }
            Event::RequestCompleted { kind, result, .. } => {
                let follow_up = match kind {
                    RequestKind::OpenInitialTimeline if result.is_err() => {
                        self.timeline = TimelineState::OpenFailed;
                        None
                    }
                    RequestKind::FetchTimelineWindow { .. } => {
                        self.complete_timeline_window(result.is_ok())
                    }
                    RequestKind::CatchUpTimeline { .. } => self.complete_timeline_catch_up(),
                    _ => return,
                };
                effects.operations(follow_up);
                let message = match result {
                    Err(RequestError::SyndApi(error)) => synd_api_error_message(error),
                    Err(RequestError::TimelinePreview(error)) => {
                        format!("failed to generate timeline excerpts: {error}")
                    }
                    _ => return,
                };
                effects.emit(Event::request_failed(kind, message));
            }
            _ => {}
        }
    }

    fn key_layers(&self) -> &[Layer] {
        &[Layer::List, Layer::Entries]
    }

    fn render(&self, frame: &mut ratatui::Frame<'_>, cx: &RenderContext<'_>) {
        self.list
            .render(cx.frame.content, frame.buffer_mut(), &cx.ui);
    }
}
