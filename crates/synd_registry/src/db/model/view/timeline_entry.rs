use chrono::{DateTime, Utc};
use synd_feed::{
    entry::Entry,
    types::{FeedMeta, SubscriptionLabels},
};
use toasty::{
    Json, Model,
    stmt::{Expr, IntoExpr},
};

use crate::{
    db::model::{FeedUrl, SubscriberId, Timeline, timeline::TimelineId},
    timeline::query::TimelineEntryCursor,
};

/// A live timeline entry with its feed metadata and the timeline owner's subscription labels.
// TODO: Preserve the view DDL from migration 0013 when switching migration generators (#485).
#[derive(Debug, Model)]
#[table = "timeline_entry_list"]
#[key(timeline_id, entry_id)]
pub(crate) struct TimelineEntryView {
    timeline_id: TimelineId,
    pub(crate) entry_id: String,
    // SQLx stores order times as RFC 3339 text with a numeric UTC offset.
    pub(crate) order_time: String,
    #[column(type = text)]
    pub(crate) entry: Json<Entry>,
    pub(crate) feed_url: FeedUrl,
    #[column(type = text)]
    pub(crate) feed_meta: Json<FeedMeta>,
    #[column(type = text)]
    pub(crate) subscription_labels: Json<SubscriptionLabels>,
}

impl TimelineEntryView {
    pub(crate) fn on_timeline(id: TimelineId, subscriber_id: SubscriberId) -> Expr<bool> {
        Self::fields().timeline_id().in_query(
            Timeline::filter_by_id(id)
                .filter(Timeline::fields().subscriber_id().eq(subscriber_id))
                .select(Timeline::fields().id()),
        )
    }

    pub(crate) fn in_time_range(
        since: Option<DateTime<Utc>>,
        until: Option<DateTime<Utc>>,
    ) -> Expr<bool> {
        let lower = since.map(|time| Self::fields().order_time().ge(time.to_rfc3339()));
        let upper = until.map(|time| Self::fields().order_time().lt(time.to_rfc3339()));
        Expr::and_all(lower.into_iter().chain(upper))
    }

    pub(crate) fn after_cursor(after: Option<&TimelineEntryCursor>) -> Expr<bool> {
        match after {
            Some(cursor) => (Self::fields().order_time(), Self::fields().entry_id())
                .into_expr()
                .lt((cursor.order_time().to_rfc3339(), cursor.entry_id().as_str())),
            None => true.into_expr(),
        }
    }
}

/// Latest change per timeline entry, including tombstones without a subscription.
#[derive(Debug, Model)]
#[table = "timeline_entry_changes"]
#[key(timeline_id, entry_id)]
pub(crate) struct TimelineEntryChangeView {
    timeline_id: TimelineId,
    pub(crate) entry_id: String,
    pub(crate) seq: i64,
    pub(crate) order_time: String,
    pub(crate) removed: bool,
    pub(crate) entry_json: String,
    pub(crate) feed_url: String,
    pub(crate) meta_json: Option<String>,
    pub(crate) labels_json: String,
}
