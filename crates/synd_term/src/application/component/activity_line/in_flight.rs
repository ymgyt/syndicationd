use indexmap::IndexMap;

use crate::application::{RequestId, RequestKind};

/// Tracks unfinished requests in emission order for the activity line.
#[derive(Default)]
pub(super) struct InFlightRequests {
    requests: IndexMap<RequestId, InFlightRequest>,
    throbber_step: i8,
}

/// Application-visible state of one registered request.
struct InFlightRequest {
    kind: RequestKind,
    progress: Option<RequestProgress>,
}

/// Determinate progress available for selected request kinds.
pub(super) enum RequestProgress {
    TimelineWindow { loaded: usize, target: usize },
}

/// The request selected for display, together with the number of other active requests.
pub(super) struct InFlightStatus<'a> {
    pub(super) kind: &'a RequestKind,
    pub(super) progress: Option<&'a RequestProgress>,
    pub(super) throbber_step: i8,
    pub(super) other_count: usize,
}

impl InFlightRequests {
    pub(super) fn register(&mut self, request_id: RequestId, kind: RequestKind) {
        let progress = match &kind {
            RequestKind::FetchTimelineWindow { limit } => Some(RequestProgress::TimelineWindow {
                loaded: 0,
                target: *limit,
            }),
            _ => None,
        };
        let previous = self
            .requests
            .insert(request_id, InFlightRequest { kind, progress });
        assert!(previous.is_none(), "driver emitted a duplicate request id");
        if self.requests.len() == 1 {
            self.throbber_step = 0;
        }
    }

    pub(super) fn advance_timeline_window(&mut self, request_id: RequestId, loaded: usize) {
        self.requests
            .get_mut(&request_id)
            .expect("driver emitted progress for an unknown request")
            .add_timeline_window_chunk(loaded);
    }

    pub(super) fn complete(&mut self, request_id: RequestId, kind: &RequestKind) {
        let finished = self
            .requests
            .shift_remove(&request_id)
            .expect("driver completed an unknown request");
        assert_eq!(
            &finished.kind, kind,
            "driver completed a different request kind"
        );
    }

    pub(super) fn tick(&mut self) {
        self.throbber_step = self.throbber_step.wrapping_add(1);
    }

    pub(super) fn status(&self) -> Option<InFlightStatus<'_>> {
        let request = self
            .requests
            .values()
            .rev()
            .find(|request| request.progress.is_some())
            .or_else(|| self.requests.last().map(|(_, request)| request))?;
        Some(InFlightStatus {
            kind: &request.kind,
            progress: request.progress.as_ref(),
            throbber_step: self.throbber_step,
            other_count: self.requests.len() - 1,
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }
}

impl InFlightRequest {
    fn add_timeline_window_chunk(&mut self, loaded: usize) {
        let Some(RequestProgress::TimelineWindow {
            loaded: current,
            target,
        }) = self.progress.as_mut()
        else {
            panic!("driver emitted a timeline chunk for a non-window request");
        };
        *current = current.saturating_add(loaded).min(*target);
    }
}
