use sqlx::{Sqlite, Transaction};
use synd_feed::{entry::EntryId, types::FeedUrl};

use super::{
    codec::encode_feed_meta_json,
    entry,
    error::{IntoDbResult, SqliteError, SqliteResult},
};
use crate::{FeedId, RegistryDbResult, db::FeedDb, entry::Entries, feed::FeedUpdate};

pub(super) async fn resolve_id(
    tx: &mut Transaction<'_, Sqlite>,
    feed_url: &FeedUrl,
) -> SqliteResult<FeedId> {
    sqlx::query_scalar("SELECT id FROM feed WHERE url = ?")
        .bind(feed_url.as_str())
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| SqliteError::not_found("feed", feed_url.as_str()))
}

async fn apply_update(tx: &mut Transaction<'_, Sqlite>, update: &FeedUpdate) -> SqliteResult<()> {
    let feed_id = resolve_id(tx, &update.source().feed_url).await?;
    upsert_snapshot(tx, feed_id, update).await?;
    entry::apply_changes(tx, feed_id, update.entry_changes()).await?;
    entry::sync_membership(
        tx,
        feed_id,
        update.membership(),
        update.preserve_membership(),
    )
    .await?;
    Ok(())
}

async fn upsert_snapshot(
    tx: &mut Transaction<'_, Sqlite>,
    feed_id: FeedId,
    update: &FeedUpdate,
) -> SqliteResult<()> {
    let meta_json = encode_feed_meta_json(update.meta())?;
    sqlx::query(
        r#"
            INSERT INTO feed_snapshot (feed_id, meta_json, body_blob_pk)
            VALUES (?, ?, ?)
            ON CONFLICT(feed_id) DO UPDATE SET
                meta_json = excluded.meta_json,
                body_blob_pk = excluded.body_blob_pk
            "#,
    )
    .bind(feed_id)
    .bind(meta_json)
    .bind(update.source().body_blob.pk())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

impl FeedDb for super::SqliteRegistryTx<'_> {
    async fn find_entries(&mut self, entry_ids: &[EntryId]) -> RegistryDbResult<Entries> {
        entry::find(&mut self.tx, entry_ids).await.db()
    }

    async fn apply_feed_update(&mut self, update: &FeedUpdate) -> RegistryDbResult<()> {
        apply_update(&mut self.tx, update).await.db()
    }
}
