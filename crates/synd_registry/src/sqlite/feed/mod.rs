use sqlx::{Sqlite, Transaction};
use synd_feed::{entry::EntryId, types::FeedUrl};

use super::{
    codec::encode_feed_meta_json,
    entry,
    error::{IntoDbResult, SqliteError, SqliteResult},
};
use crate::{RegistryDbResult, db::FeedDb, entry::Entries, feed::FeedUpdate};

/// Registers the URL in the feed ledger and returns its pk.
pub(super) async fn upsert_pk(
    tx: &mut Transaction<'_, Sqlite>,
    feed_url: &FeedUrl,
) -> SqliteResult<i64> {
    let row = sqlx::query_as::<_, PkRow>(
        r#"
            INSERT INTO feed (url)
            VALUES (?)
            ON CONFLICT(url) DO UPDATE SET
                url = excluded.url
            RETURNING pk
            "#,
    )
    .bind(feed_url.as_str())
    .fetch_one(&mut **tx)
    .await?;

    Ok(row.pk)
}

pub(super) async fn resolve_pk(
    tx: &mut Transaction<'_, Sqlite>,
    feed_url: &FeedUrl,
) -> SqliteResult<i64> {
    let row = sqlx::query_as::<_, PkRow>(
        r#"
            SELECT pk
            FROM feed
            WHERE url = ?
            "#,
    )
    .bind(feed_url.as_str())
    .fetch_optional(&mut **tx)
    .await?;

    row.map(|row| row.pk)
        .ok_or_else(|| SqliteError::not_found("feed", feed_url.as_str()))
}

async fn apply_update(tx: &mut Transaction<'_, Sqlite>, update: &FeedUpdate) -> SqliteResult<()> {
    let feed_pk = resolve_pk(tx, &update.source().feed_url).await?;
    upsert_snapshot(tx, feed_pk, update).await?;
    entry::apply_changes(tx, feed_pk, update.entry_changes()).await?;
    entry::sync_membership(
        tx,
        feed_pk,
        update.membership(),
        update.preserve_membership(),
    )
    .await?;
    Ok(())
}

async fn upsert_snapshot(
    tx: &mut Transaction<'_, Sqlite>,
    feed_pk: i64,
    update: &FeedUpdate,
) -> SqliteResult<()> {
    let meta_json = encode_feed_meta_json(update.meta())?;
    sqlx::query(
        r#"
            INSERT INTO feed_snapshot (feed_pk, meta_json, body_blob_pk)
            VALUES (?, ?, ?)
            ON CONFLICT(feed_pk) DO UPDATE SET
                meta_json = excluded.meta_json,
                body_blob_pk = excluded.body_blob_pk
            "#,
    )
    .bind(feed_pk)
    .bind(meta_json)
    .bind(update.source().body_blob.pk())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct PkRow {
    pk: i64,
}

impl FeedDb for super::SqliteRegistryTx<'_> {
    async fn load_entries(&mut self, entry_ids: &[EntryId]) -> RegistryDbResult<Entries> {
        entry::load(&mut self.tx, entry_ids).await.db()
    }

    async fn apply_feed_update(&mut self, update: &FeedUpdate) -> RegistryDbResult<()> {
        apply_update(&mut self.tx, update).await.db()
    }
}

#[cfg(test)]
mod tests;
