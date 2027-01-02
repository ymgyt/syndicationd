use std::{
    fmt::{self, Display},
    sync::Arc,
};

use crate::ui::widgets::{filter::FilterCriteria, tabs::Tab};
use client::{Excerpt, FeedUrl, payload};
use domain::labels::Labels;
use domain::legacy::{self, Requirement};
use html::Article;
use url::Url;

use crate::{
    application::{Generation, Populate, RequestError, RequestId, RequestKind},
    external_tools::OpenBrowserError,
    types::gh::{IssueContext, Notification, NotificationId, PullRequestContext},
};

/// Feed facts, separated by request correlation shape.
#[derive(Debug)]
pub(crate) enum FeedsEvent {
    Request {
        request_id: RequestId,
        event: FeedRequestEvent,
    },
    RegistryWatchReady,
    Registry(domain::event::Event),
}

/// Successful feed fact produced by a registered request.
#[derive(Debug)]
pub(crate) enum FeedRequestEvent {
    SubscribeCompleted {
        input: payload::SubscribeInput,
        outcome: payload::SubscribeOutcome,
    },
    FeedUnsubscribed {
        subscription_id: payload::SubscriptionId,
    },
    SubscriptionFetched {
        request_id: payload::SubscriptionRequestId,
        feed: Box<payload::SubscriptionPayload>,
    },
    SubscriptionsFetched {
        generation: Generation,
        populate: Populate,
        subscription: payload::ListSubscriptionsOutput,
    },
    InitialTimelineOpened {
        timeline_id: payload::TimelineId,
        last_seq: i64,
    },
    TimelineWindowChunkFetched {
        entries: Vec<payload::EntryPayload<Excerpt>>,
        populate: Populate,
    },
    TimelineEntryChangesFetched {
        changes: Vec<payload::TimelineEntryChange<Excerpt>>,
        seq: i64,
    },
}

/// Successful GitHub fact produced by a registered request.
#[derive(Debug)]
pub(crate) enum GhEvent {
    NotificationsFetched {
        generation: Generation,
        populate: Populate,
        notifications: Vec<Notification>,
    },
    IssueFetched {
        generation: Generation,
        notification_id: NotificationId,
        issue: IssueContext,
    },
    PullRequestFetched {
        generation: Generation,
        notification_id: NotificationId,
        pull_request: PullRequestContext,
    },
    NotificationMarkedAsDone {
        notification_id: NotificationId,
    },
}

/// Failure of a synchronous operation that is not a registered request.
#[derive(Debug)]
pub(crate) enum OperationError {
    OpenBrowser(OpenBrowserError),
    OpenTextBrowser(OpenBrowserError),
}

/// Fact that already happened and can update application state.
#[derive(Debug, strum::EnumDiscriminants)]
#[strum_discriminants(name(EventKind), derive(Hash))]
pub(crate) enum Event {
    TabChanged(Tab),
    GhFilterEditingFinished,
    SubscriptionSubmitted {
        mode: crate::command::SubscriptionMode,
        input: payload::SubscribeInput,
    },
    SubscriptionDuplicate,
    UnsubscriptionRequested(crate::command::UnsubscribeTarget),
    ArticleRequested(Url),
    ErrorReported(String),
    FeedFilterChanged {
        requirement: Requirement,
        criteria: FilterCriteria,
    },
    GhFilterChanged(FilterCriteria),
    FeedCategoriesChanged(Vec<legacy::Category<'static>>),
    GhCategoriesChanged {
        populate: Populate,
        categories: Vec<legacy::Category<'static>>,
    },
    ApiAccessReady,
    RequestEmitted {
        request_id: RequestId,
        kind: RequestKind,
    },
    RequestCompleted {
        request_id: RequestId,
        kind: RequestKind,
        result: Result<(), RequestError>,
    },

    Feeds(FeedsEvent),
    ArticleFetched {
        request_id: RequestId,
        generation: Generation,
        article: Arc<Article>,
    },
    Gh {
        request_id: RequestId,
        event: GhEvent,
    },

    SubscriptionEditRequested {
        url: FeedUrl,
        polling: payload::PollingPolicy,
        labels: Labels,
    },

    OperationFailed {
        error: OperationError,
    },
}

impl Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GhFilterEditingFinished => f.write_str("GhFilterEditingFinished"),
            Self::SubscriptionSubmitted { .. } => f.write_str("SubscriptionSubmitted"),
            Self::SubscriptionDuplicate => f.write_str("SubscriptionDuplicate"),
            Self::UnsubscriptionRequested(_) => f.write_str("UnsubscriptionRequested"),
            Self::ArticleRequested(_) => f.write_str("ArticleRequested"),
            Self::ErrorReported(_) => f.write_str("ErrorReported"),
            Self::FeedFilterChanged { .. } => f.write_str("FeedFilterChanged"),
            Self::GhFilterChanged(_) => f.write_str("GhFilterChanged"),
            Self::FeedCategoriesChanged(_) => f.write_str("FeedCategoriesChanged"),
            Self::GhCategoriesChanged { .. } => f.write_str("GhCategoriesChanged"),
            Self::ApiAccessReady => f.write_str("ApiAccessReady"),
            Self::TabChanged(tab) => write!(f, "TabChanged({tab:?})"),
            Self::RequestEmitted { request_id, kind } => {
                write!(f, "RequestEmitted({request_id:?}, {kind:?})")
            }
            Self::RequestCompleted {
                request_id,
                result: Ok(()),
                ..
            } => write!(f, "RequestCompleted({request_id:?}, Ok)"),
            Self::RequestCompleted {
                request_id,
                result: Err(_),
                ..
            } => write!(f, "RequestCompleted({request_id:?}, Err)"),
            Self::Feeds(FeedsEvent::Request { request_id, event }) => {
                write!(f, "Feeds::Request({request_id:?}, {})", event.name())
            }
            Self::Feeds(FeedsEvent::RegistryWatchReady) => f.write_str("Feeds::RegistryWatchReady"),
            Self::Feeds(FeedsEvent::Registry(_)) => f.write_str("Feeds::Registry"),
            Self::ArticleFetched { request_id, .. } => write!(f, "ArticleFetched({request_id:?})"),
            Self::Gh {
                request_id, event, ..
            } => {
                write!(f, "Gh({request_id:?}, {})", event.name())
            }
            Self::SubscriptionEditRequested { .. } => f.write_str("SubscriptionEditRequested"),
            Self::OperationFailed { error } => {
                write!(f, "OperationFailed({})", error.name())
            }
        }
    }
}

impl FeedRequestEvent {
    fn name(&self) -> &'static str {
        match self {
            Self::SubscribeCompleted { .. } => "SubscribeCompleted",
            Self::FeedUnsubscribed { .. } => "FeedUnsubscribed",
            Self::SubscriptionFetched { .. } => "SubscriptionFetched",
            Self::SubscriptionsFetched { .. } => "SubscriptionsFetched",
            Self::InitialTimelineOpened { .. } => "InitialTimelineOpened",
            Self::TimelineWindowChunkFetched { .. } => "TimelineWindowChunkFetched",
            Self::TimelineEntryChangesFetched { .. } => "TimelineEntryChangesFetched",
        }
    }
}

impl GhEvent {
    fn name(&self) -> &'static str {
        match self {
            Self::NotificationsFetched { .. } => "NotificationsFetched",
            Self::IssueFetched { .. } => "IssueFetched",
            Self::PullRequestFetched { .. } => "PullRequestFetched",
            Self::NotificationMarkedAsDone { .. } => "NotificationMarkedAsDone",
        }
    }
}

impl OperationError {
    fn name(&self) -> &'static str {
        match self {
            Self::OpenBrowser(_) => "OpenBrowser",
            Self::OpenTextBrowser(_) => "OpenTextBrowser",
        }
    }
}
