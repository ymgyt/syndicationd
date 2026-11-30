use sqlx::{Sqlite, Transaction};
use synd_feed::{entry::EntryId, types::FeedUrl};

use super::{
    codec::{decode_stored_entry, decode_stored_feed_meta},
    error::{DecodeResultExt, IntoDbResult, SqliteError, SqliteResult},
};
use crate::{
    FeedRegistryError, RegistryDbResult,
    db::{InsertTimelineOutcome, TimelineDb, model::view::TimelineEntryChangeView},
    entry::SubscribedEntry,
    event::TimelineCreatedEvent,
    query::{TimelineChange, TimelineEntry, TimelineEntryCursor, TimelinesQuery},
    subscription::{SubscriberId, SubscriptionKey},
    timeline::{
        EntryMemberships, FilterContexts, MembershipChange, SelectionEntries, SubscriberTimeline,
        Timeline, TimelineId,
    },
};

mod membership;

impl TryFrom<TimelineEntryChangeView> for TimelineChange {
    type Error = SqliteError;

    fn try_from(row: TimelineEntryChangeView) -> SqliteResult<Self> {
        if row.removed {
            return Ok(Self::Remove {
                entry_id: EntryId::parse(row.entry_id).decode()?,
            });
        }
        let meta_json = row.meta_json.ok_or_else(|| {
            SqliteError::decode_message("timeline change row without feed snapshot")
        })?;
        let entry = decode_stored_entry(&row.entry_id, &row.entry_json)?;
        Ok(Self::Upsert(Box::new(TimelineEntry {
            cursor: TimelineEntryCursor::new(row.order_time.parse().decode()?, entry.id().clone()),
            subscribed_entry: SubscribedEntry {
                entry,
                feed_meta: decode_stored_feed_meta(&row.feed_url, &meta_json)?,
                subscription_labels: serde_json::from_str(&row.labels_json)?,
            },
        })))
    }
}

async fn insert_timeline(
    tx: &mut Transaction<'_, Sqlite>,
    timeline: &TimelineCreatedEvent,
) -> SqliteResult<InsertTimelineOutcome> {
    let result = sqlx::query(
        r#"
        INSERT INTO timeline (timeline_id, subscriber_id, name, filter_expression)
        VALUES (?, ?, ?, ?)
        ON CONFLICT (subscriber_id, name) DO NOTHING
        "#,
    )
    .bind(timeline.timeline_id)
    .bind(timeline.subscriber_id.as_str())
    .bind(&timeline.name)
    .bind(&timeline.filter.expression)
    .execute(&mut **tx)
    .await?;
    Ok(if result.rows_affected() == 0 {
        InsertTimelineOutcome::NameAlreadyExists
    } else {
        InsertTimelineOutcome::Inserted
    })
}

async fn subscriber_timeline_ids(
    tx: &mut Transaction<'_, Sqlite>,
    subscriber_id: &SubscriberId,
) -> SqliteResult<Vec<TimelineId>> {
    Ok(
        sqlx::query_scalar("SELECT timeline_id FROM timeline WHERE subscriber_id = ?")
            .bind(subscriber_id.as_str())
            .fetch_all(&mut **tx)
            .await?,
    )
}

async fn apply_feed_unsubscribed(
    tx: &mut Transaction<'_, Sqlite>,
    subscription: &SubscriptionKey,
) -> SqliteResult<Vec<TimelineId>> {
    let subscriber_id = &subscription.subscriber_id;
    let mut changed = Vec::new();
    for timeline_id in subscriber_timeline_ids(tx, subscriber_id).await? {
        if remove_feed_entries(tx, timeline_id, &subscription.feed_url).await? {
            changed.push(timeline_id);
        }
    }
    Ok(changed)
}

async fn remove_feed_entries(
    tx: &mut Transaction<'_, Sqlite>,
    timeline_id: TimelineId,
    feed_url: &FeedUrl,
) -> SqliteResult<bool> {
    let candidates = sqlx::query_scalar::<_, i64>(
        r#"
            SELECT COUNT(*)
            FROM timeline_entry AS te
            WHERE te.timeline_id = ?
              AND te.deleted = 0
              AND te.entry_id IN (
                SELECT e.entry_id
                FROM entry AS e
                INNER JOIN feed AS f
                    ON f.pk = e.feed_pk
                WHERE f.url = ?
              )
            "#,
    )
    .bind(timeline_id)
    .bind(feed_url.as_str())
    .fetch_one(&mut **tx)
    .await?;
    if candidates == 0 {
        return Ok(false);
    }

    // Removal keeps the row as a tombstone so syncing clients observe it
    // through the seq bump. Every row gets its own seq: change pagination
    // pages by seq alone, so rows sharing a seq would be lost at page
    // boundaries
    let base_seq = alloc_seq_range(tx, timeline_id, candidates).await?;
    sqlx::query(
        r#"
            UPDATE timeline_entry
            SET
                deleted = 1,
                seq = ? + ranked.rn
            FROM (
                SELECT
                    te.entry_id,
                    ROW_NUMBER() OVER (ORDER BY te.entry_id) AS rn
                FROM timeline_entry AS te
                WHERE te.timeline_id = ?
                  AND te.deleted = 0
                  AND te.entry_id IN (
                    SELECT e.entry_id
                    FROM entry AS e
                    INNER JOIN feed AS f
                        ON f.pk = e.feed_pk
                    WHERE f.url = ?
                  )
            ) AS ranked
            WHERE timeline_entry.timeline_id = ?
              AND timeline_entry.entry_id = ranked.entry_id
            "#,
    )
    .bind(base_seq)
    .bind(timeline_id)
    .bind(feed_url.as_str())
    .bind(timeline_id)
    .execute(&mut **tx)
    .await?;

    Ok(true)
}

/// Takes the next change seq of one timeline.
async fn next_seq(tx: &mut Transaction<'_, Sqlite>, timeline_id: TimelineId) -> SqliteResult<i64> {
    Ok(alloc_seq_range(tx, timeline_id, 1).await? + 1)
}

/// Allocates `count` change seqs of one timeline in one contiguous range.
/// The allocated seqs are `base + 1 ..= base + count` where `base` is the
/// returned value.
async fn alloc_seq_range(
    tx: &mut Transaction<'_, Sqlite>,
    timeline_id: TimelineId,
    count: i64,
) -> SqliteResult<i64> {
    let last_seq = sqlx::query_scalar::<_, i64>(
        r#"
            UPDATE timeline
            SET last_seq = last_seq + ?
            WHERE timeline_id = ?
            RETURNING last_seq
            "#,
    )
    .bind(count)
    .bind(timeline_id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(last_seq - count)
}

impl TimelineDb for super::SqliteRegistryTx<'_> {
    async fn load_timeline(
        &mut self,
        subscriber_id: &SubscriberId,
        timeline_id: TimelineId,
    ) -> RegistryDbResult<Option<Timeline>> {
        sqlx::query_as(
            r#"SELECT timeline_id AS id, name, last_seq, filter_expression
               FROM timeline WHERE subscriber_id = ? AND timeline_id = ?"#,
        )
        .bind(subscriber_id.as_str())
        .bind(timeline_id)
        .fetch_optional(&mut *self.tx)
        .await
        .map_err(SqliteError::from)
        .db()
    }

    async fn save_timeline(
        &mut self,
        subscriber_id: &SubscriberId,
        timeline: &Timeline,
    ) -> Result<(), FeedRegistryError> {
        let result = sqlx::query(
            r#"UPDATE timeline
               SET name = ?, filter_expression = ?
               WHERE subscriber_id = ? AND timeline_id = ?"#,
        )
        .bind(&timeline.name)
        .bind(&timeline.filter.expression)
        .bind(subscriber_id.as_str())
        .bind(timeline.id)
        .execute(&mut *self.tx)
        .await;
        match result {
            Ok(result) if result.rows_affected() == 0 => Err(FeedRegistryError::TimelineNotFound {
                timeline_id: timeline.id,
            }),
            Ok(_) => Ok(()),
            Err(sqlx::Error::Database(err)) if err.is_unique_violation() => {
                Err(FeedRegistryError::TimelineNameAlreadyExists {
                    name: timeline.name.clone(),
                })
            }
            Err(err) => Err(SqliteError::from(err)).db().map_err(Into::into),
        }
    }

    async fn list_timelines(&mut self, query: TimelinesQuery) -> RegistryDbResult<Vec<Timeline>> {
        // TODO: Move this read with the projector transaction so it sees uncommitted changes (#485).
        sqlx::query_as(
            r#"SELECT timeline_id AS id, name, last_seq, filter_expression
               FROM timeline WHERE subscriber_id = ? ORDER BY name"#,
        )
        .bind(query.subscriber_id.as_str())
        .fetch_all(&mut *self.tx)
        .await
        .map_err(SqliteError::from)
        .db()
    }

    async fn insert_timeline(
        &mut self,
        timeline: &TimelineCreatedEvent,
    ) -> RegistryDbResult<InsertTimelineOutcome> {
        insert_timeline(&mut self.tx, timeline).await.db()
    }

    async fn subscribed_entry_ids(
        &mut self,
        subscriber_id: &SubscriberId,
    ) -> RegistryDbResult<Vec<(FeedUrl, EntryId)>> {
        sqlx::query_as(
            r#"SELECT f.url, e.entry_id
               FROM feed_subscription AS s
               JOIN feed AS f ON f.pk = s.feed_pk
               JOIN entry AS e ON e.feed_pk = f.pk
               WHERE s.subscriber_id = ?
               ORDER BY f.url, e.entry_id"#,
        )
        .bind(subscriber_id.as_str())
        .fetch_all(&mut *self.tx)
        .await
        .map_err(SqliteError::from)
        .db()
    }

    async fn snapshot_entry_ids(&mut self, feed_url: &FeedUrl) -> RegistryDbResult<Vec<EntryId>> {
        sqlx::query_scalar(
            r#"SELECT fe.entry_id
               FROM feed_entry AS fe
               JOIN feed AS f ON f.pk = fe.feed_pk
               WHERE f.url = ?
               ORDER BY fe.entry_id"#,
        )
        .bind(feed_url.as_str())
        .fetch_all(&mut *self.tx)
        .await
        .map_err(SqliteError::from)
        .db()
    }

    async fn all_timelines(&mut self) -> RegistryDbResult<Vec<SubscriberTimeline>> {
        membership::all_timelines(&mut self.tx).await.db()
    }

    async fn load_filter_contexts(
        &mut self,
        feed_urls: &[FeedUrl],
    ) -> RegistryDbResult<FilterContexts> {
        membership::load_filter_contexts(&mut self.tx, feed_urls)
            .await
            .db()
    }

    async fn load_selection_entries(
        &mut self,
        entry_ids: &[EntryId],
    ) -> RegistryDbResult<SelectionEntries> {
        membership::load_selection_entries(&mut self.tx, entry_ids)
            .await
            .db()
    }

    async fn load_entry_memberships(
        &mut self,
        entry_ids: &[EntryId],
    ) -> RegistryDbResult<EntryMemberships> {
        membership::load_entry_memberships(&mut self.tx, entry_ids)
            .await
            .db()
    }

    async fn apply_membership_changes(
        &mut self,
        entry_id: &EntryId,
        changes: &[MembershipChange],
    ) -> RegistryDbResult<()> {
        membership::apply(&mut self.tx, entry_id, changes)
            .await
            .db()
    }

    async fn apply_feed_unsubscribed(
        &mut self,
        subscription: &SubscriptionKey,
    ) -> RegistryDbResult<Vec<TimelineId>> {
        apply_feed_unsubscribed(&mut self.tx, subscription)
            .await
            .db()
    }
}

#[cfg(test)]
mod tests;
