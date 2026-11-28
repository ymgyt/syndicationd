use ratatui::{
    Frame,
    prelude::{Buffer, Constraint, Layout, Rect},
    widgets::{Paragraph, StatefulWidget, Widget, Wrap},
};
use tracing::{error, warn};
use tuiframework::Component;

mod in_flight;

use self::in_flight::{InFlightRequests, InFlightStatus, RequestProgress};
use super::{Components, RenderContext};
use crate::{
    application::{effects::Effects, request::synd_api_error_message},
    crossterm::event::Event as TerminalEvent,
    event::{Event, FeedRequestEvent, FeedsEvent, OperationError},
    ui::{
        Context,
        widgets::throbber::{
            Throbber, ThrobberState,
            throbber::{self, WhichUse},
        },
    },
};

/// Shows application-wide progress and errors above the key hints.
#[derive(Default)]
pub(super) struct ActivityLine {
    in_flight: InFlightRequests,
    error_message: Option<String>,
}

impl ActivityLine {
    fn operation_error_message(error: &OperationError) -> String {
        match error {
            OperationError::OpenBrowser(error) => format!("open browser: {error}"),
            OperationError::OpenTextBrowser(error) => format!("open text browser: {error}"),
            OperationError::PersistCredential(error) => error.to_string(),
            OperationError::SetCredential(error) => synd_api_error_message(error),
        }
    }

    fn render_in_flight(
        area: Rect,
        buf: &mut Buffer,
        cx: &Context<'_>,
        status: &InFlightStatus<'_>,
    ) {
        let suffix = match status.other_count {
            0 => String::new(),
            count => format!(" (+{count})"),
        };
        let label = match status.progress {
            Some(RequestProgress::TimelineWindow { loaded, target }) => {
                format!("{} {loaded}/{target}", status.kind.label())
            }
            None => status.kind.label().into_owned(),
        };
        let suffix_width = u16::try_from(suffix.chars().count()).unwrap_or(u16::MAX);
        let [spinner_area, label_area, suffix_area] = Layout::horizontal([
            Constraint::Length(2),
            Constraint::Fill(1),
            Constraint::Length(suffix_width),
        ])
        .areas(area);

        let mut throbber_state = ThrobberState::default();
        throbber_state.calc_step(status.throbber_step);
        StatefulWidget::render(
            Throbber::default()
                .throbber_set(throbber::BRAILLE_EIGHT_DOUBLE)
                .use_type(WhichUse::Spin),
            spinner_area,
            buf,
            &mut throbber_state,
        );
        Paragraph::new(label)
            .style(cx.theme.prompt.background)
            .render(label_area, buf);
        Paragraph::new(suffix)
            .style(cx.theme.prompt.background)
            .render(suffix_area, buf);
    }
}

impl Component<Components> for ActivityLine {
    fn render(&self, frame: &mut Frame<'_>, cx: &RenderContext<'_>) {
        let area = cx.frame.activity;
        let buf = frame.buffer_mut();
        if let Some(message) = &self.error_message {
            Paragraph::new(message.as_str())
                .wrap(Wrap { trim: true })
                .style(cx.ui.theme.error.message)
                .render(area, buf);
        } else if let Some(status) = self.in_flight.status() {
            Self::render_in_flight(area, buf, &cx.ui, &status);
        }
    }

    fn tick(&mut self) {
        self.in_flight.tick();
    }

    fn is_busy(&self) -> bool {
        self.error_message.is_none() && !self.in_flight.is_empty()
    }

    fn on_input(&mut self, input: &TerminalEvent, _: bool, _: &mut Effects) {
        if matches!(input, TerminalEvent::Key(_) | TerminalEvent::Paste(_)) {
            self.error_message = None;
        }
    }

    fn subscribes(&self, event: &Event) -> bool {
        matches!(
            event,
            Event::RequestEmitted { .. }
                | Event::RequestCompleted { .. }
                | Event::Feeds(FeedsEvent::Request {
                    event: FeedRequestEvent::TimelineWindowChunkFetched { .. },
                    ..
                })
                | Event::CredentialRefreshFailed { .. }
                | Event::OperationFailed { .. }
                | Event::ErrorReported(_)
        )
    }

    fn apply_event(&mut self, event: &Event, _: &mut Effects) {
        match event {
            Event::RequestEmitted { request_id, kind } => {
                self.in_flight.register(*request_id, kind.clone());
            }
            Event::Feeds(FeedsEvent::Request {
                request_id,
                event: FeedRequestEvent::TimelineWindowChunkFetched { entries, .. },
            }) => {
                self.in_flight
                    .advance_timeline_window(*request_id, entries.len());
            }
            Event::RequestCompleted {
                request_id, kind, ..
            } => self.in_flight.complete(*request_id, kind),
            Event::CredentialRefreshFailed { error } => {
                warn!(%error, "credential refresh failed");
                self.error_message = Some(error.to_string());
            }
            Event::ErrorReported(message) => self.error_message = Some(message.clone()),
            Event::OperationFailed { error } => {
                let message = Self::operation_error_message(error);
                error!(%message, "application operation failed");
                self.error_message = Some(message);
            }
            _ => {}
        }
    }
}
