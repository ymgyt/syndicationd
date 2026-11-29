use sqlx::{Acquire, FromRow, Sqlite, Transaction};
use synd_feed::{entry::EntryId, types::FeedUrl};
use tracing::warn;

use super::next_seq;
use crate::{
    sqlite::{codec::decode_stored_entry, error::SqliteResult},
    subscription::SubscriberId,
    timeline::{
        EntryMemberships, FilterContext, FilterContexts, MembershipChange, SelectionEntries,
        SubscriberTimeline, Timeline, TimelineId,
    },
};

#[derive(sqlx::FromRow)]
struct TimelineRow {
    subscriber_id: String,
    #[sqlx(flatten)]
    timeline: Timeline,
}

impl From<TimelineRow> for SubscriberTimeline {
    fn from(row: TimelineRow) -> Self {
        Self {
            subscriber_id: SubscriberId::new(row.subscriber_id),
            timeline: row.timeline,
        }
    }
}

pub(super) async fn all_timelines(
    tx: &mut Transaction<'_, Sqlite>,
) -> SqliteResult<Vec<SubscriberTimeline>> {
    let rows = sqlx::query(
        r#"SELECT timeline_id AS id, name, last_seq, filter_expression, subscriber_id FROM timeline
           ORDER BY subscriber_id, timeline_id"#,
    )
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .iter()
        .filter_map(|row| match TimelineRow::from_row(row) {
            Ok(timeline) => Some(timeline.into()),
            Err(error) => {
                warn!(%error, "skipping invalid stored timeline");
                None
            }
        })
        .collect())
}

pub(super) async fn load_filter_contexts(
    tx: &mut Transaction<'_, Sqlite>,
    feeds: &[FeedUrl],
) -> SqliteResult<FilterContexts> {
    let rows = sqlx::query_as::<_, (FeedUrl, String, String)>(
        r#"SELECT f.url, s.subscriber_id, s.labels_json FROM feed AS f
           JOIN feed_subscription AS s ON s.feed_pk = f.pk
           WHERE f.url IN (SELECT value FROM json_each(?))"#,
    )
    .bind(serde_json::to_string(feeds)?)
    .fetch_all(&mut **tx)
    .await?;
    let mut contexts = FilterContexts::new();
    for (feed_url, subscriber_id, json) in rows {
        match serde_json::from_str(&json) {
            Ok(labels) => {
                contexts
                    .entry(feed_url)
                    .or_default()
                    .insert(SubscriberId::new(subscriber_id), FilterContext { labels });
            }
            Err(error) => {
                warn!(%error, %feed_url, %subscriber_id, "skipping invalid subscription labels");
            }
        }
    }
    Ok(contexts)
}

pub(super) async fn load_selection_entries(
    tx: &mut Transaction<'_, Sqlite>,
    ids: &[EntryId],
) -> SqliteResult<SelectionEntries> {
    let rows = sqlx::query_as::<_, (FeedUrl, String, String)>(
        r#"SELECT f.url, e.entry_id, e.entry_json FROM entry AS e
           JOIN feed AS f ON f.pk = e.feed_pk
           WHERE e.entry_id IN (SELECT value FROM json_each(?))"#,
    )
    .bind(serde_json::to_string(ids)?)
    .fetch_all(&mut **tx)
    .await?;
    let mut entries = SelectionEntries::new();
    for (feed_url, id, json) in rows {
        match decode_stored_entry(&id, &json) {
            Ok(entry) => {
                entries.insert(entry.id().clone(), (feed_url, entry));
            }
            Err(error) => warn!(%error, entry_id = id, "skipping invalid entry"),
        }
    }
    Ok(entries)
}

pub(super) async fn load_entry_memberships(
    tx: &mut Transaction<'_, Sqlite>,
    ids: &[EntryId],
) -> SqliteResult<EntryMemberships> {
    let rows = sqlx::query_as::<_, (EntryId, TimelineId)>(
        r#"SELECT entry_id, timeline_id FROM timeline_entry
           WHERE entry_id IN (SELECT value FROM json_each(?)) AND deleted = 0"#,
    )
    .bind(serde_json::to_string(ids)?)
    .fetch_all(&mut **tx)
    .await?;
    let mut memberships = EntryMemberships::new();
    for (entry, timeline) in rows {
        memberships.entry(entry).or_default().insert(timeline);
    }
    Ok(memberships)
}

pub(super) async fn apply(
    tx: &mut Transaction<'_, Sqlite>,
    entry_id: &EntryId,
    changes: &[MembershipChange],
) -> SqliteResult<()> {
    // The projector may skip a failed input and commit the rest of its batch.
    // Keep this entry's writes and sequence allocations together.
    let mut savepoint = tx.begin().await?;
    for change in changes {
        let (timeline_id, deleted) = match *change {
            MembershipChange::Upsert(id) => (id, false),
            MembershipChange::Remove(id) => (id, true),
        };
        let seq = next_seq(&mut savepoint, timeline_id).await?;
        sqlx::query(
            r#"INSERT INTO timeline_entry (timeline_id, entry_id, order_time, seq, deleted)
               SELECT ?, entry_id, order_time, ?, ? FROM entry WHERE entry_id = ?
               ON CONFLICT (timeline_id, entry_id) DO UPDATE
               SET seq = excluded.seq, deleted = excluded.deleted"#,
        )
        .bind(timeline_id)
        .bind(seq)
        .bind(deleted)
        .bind(entry_id.as_str())
        .execute(&mut *savepoint)
        .await?;
    }
    savepoint.commit().await?;
    Ok(())
}
