use chrono::{DateTime, Utc};
use synd_feed::{
    entry::{Entry, EntryId},
    types::{self, FeedMeta, SubscriptionLabels},
};
use toasty::{
    Json, Model,
    stmt::{Expr, IntoExpr},
};

use super::super::{FeedUrl, timeline::TimelineId};
use crate::{
    RegistryDbError,
    entry::SubscribedEntry,
    query::{TimelineChange, TimelineEntry},
    sqlite::codec::{decode_stored_entry, decode_stored_feed_meta},
    sqlite::document::verify_document_key,
    timeline::query::TimelineEntryCursor,
};

/// A live timeline entry with its feed metadata and the timeline owner's subscription labels.
// TODO: Preserve the view DDL from migration 0015 when switching migration generators (#485).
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

impl TryFrom<TimelineEntryView> for TimelineEntry {
    type Error = RegistryDbError;

    fn try_from(row: TimelineEntryView) -> Result<Self, Self::Error> {
        let entry = row.entry.0;
        let entry_id = EntryId::parse(row.entry_id).map_err(RegistryDbError::permanent)?;
        verify_document_key("entry id", &entry_id, entry.id())
            .map_err(RegistryDbError::permanent)?;
        let feed_meta = row.feed_meta.0;
        let feed_url =
            types::FeedUrl::try_from(row.feed_url).map_err(RegistryDbError::permanent)?;
        verify_document_key("feed URL", &feed_url, feed_meta.url())
            .map_err(RegistryDbError::permanent)?;
        let order_time = row.order_time.parse().map_err(RegistryDbError::permanent)?;
        Ok(Self {
            cursor: TimelineEntryCursor::new(order_time, entry_id),
            subscribed_entry: SubscribedEntry {
                entry,
                feed_meta,
                subscription_labels: row.subscription_labels.0,
            },
        })
    }
}

impl TryFrom<TimelineEntryChangeView> for TimelineChange {
    type Error = RegistryDbError;

    fn try_from(row: TimelineEntryChangeView) -> Result<Self, Self::Error> {
        if row.removed {
            return Ok(Self::Remove {
                entry_id: EntryId::parse(row.entry_id).map_err(RegistryDbError::permanent)?,
            });
        }
        let meta_json = row.meta_json.ok_or_else(|| {
            RegistryDbError::invariant("timeline change row without feed snapshot")
        })?;
        let entry = decode_stored_entry(&row.entry_id, &row.entry_json)?;
        Ok(Self::Upsert(Box::new(TimelineEntry {
            cursor: TimelineEntryCursor::new(
                row.order_time.parse().map_err(RegistryDbError::permanent)?,
                entry.id().clone(),
            ),
            subscribed_entry: SubscribedEntry {
                entry,
                feed_meta: decode_stored_feed_meta(&row.feed_url, &meta_json)?,
                subscription_labels: serde_json::from_str(&row.labels_json)
                    .map_err(RegistryDbError::permanent)?,
            },
        })))
    }
}
