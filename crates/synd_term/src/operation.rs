use synd_client::{FeedUrl, payload};
use url::Url;

use crate::{
    application::{Generation, Populate},
    client::gh::FetchNotificationsParams,
    types::gh::{NotificationDetail, NotificationId, ThreadId},
};

/// External side-effect request emitted by application state transitions.
#[derive(Debug)]
pub(crate) enum Operation {
    SubscribeFeed {
        input: payload::SubscribeFeedInput,
    },
    UnsubscribeFeed {
        subscription_id: payload::SubscriptionId,
        url: FeedUrl,
    },
    GetSubscription {
        request_id: payload::SubscriptionRequestId,
        subscription_id: payload::SubscriptionId,
    },
    ListSubscriptions {
        generation: Generation,
        populate: Populate,
        after: Option<String>,
        first: i64,
    },
    OpenInitialTimeline,
    FetchTimelineWindow {
        timeline_id: payload::TimelineId,
        limit: usize,
    },
    CatchUpTimeline {
        timeline_id: payload::TimelineId,
        since: i64,
    },
    WatchFeedEvents,

    FetchGhNotifications {
        generation: Generation,
        populate: Populate,
        params: FetchNotificationsParams,
    },
    FetchGhDetail {
        generation: Generation,
        detail: NotificationDetail,
    },
    MarkGhNotificationAsDone {
        id: NotificationId,
    },
    UnsubscribeGhThread {
        id: ThreadId,
    },

    OpenBrowser {
        url: Url,
    },
    FetchArticle {
        generation: Generation,
        url: Url,
    },
    OpenTextBrowser {
        url: Url,
    },
    ForceRedrawTerminal,
}
