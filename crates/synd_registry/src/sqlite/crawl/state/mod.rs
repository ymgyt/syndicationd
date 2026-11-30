use sqlx::{Row, Sqlite, Transaction, sqlite::SqliteRow};
use synd_feed::{feed::service::FeedConditionalFetch, types::FeedUrl};

use crate::sqlite::{
    SqliteRegistryTx,
    error::{DecodeResultExt, IntoDbResult, SqliteError, SqliteResult},
    feed,
};
use crate::{
    RegistryDbResult,
    crawl::state::{CrawlState, LastCrawlResult, UpsertCrawlStateCommand},
    db::{
        CrawlStateDb,
        crawl_state::{decode_error, decode_health, decode_http_status},
    },
};

impl CrawlState {
    pub(super) fn from_due_input_row(
        row: &SqliteRow,
        feed_url: &FeedUrl,
    ) -> SqliteResult<Option<Self>> {
        let Some(started_at) = row.try_get("last_started_at")? else {
            return Ok(None);
        };
        Ok(Some(Self {
            feed_url: feed_url.clone(),
            last: LastCrawlResult {
                started_at,
                finished_at: row.try_get("last_finished_at")?,
                http_status: decode_http_status(row.try_get("last_http_status")?).decode()?,
                error: decode_error(row.try_get("last_error_kind")?).decode()?,
                retry_after: row.try_get("retry_after")?,
            },
            health: decode_health(row.try_get("failure_streak")?).decode()?,
            conditional: FeedConditionalFetch {
                etag: row.try_get("etag")?,
                last_modified: row.try_get("last_modified")?,
            },
        }))
    }
}

async fn upsert(
    tx: &mut Transaction<'_, Sqlite>,
    command: UpsertCrawlStateCommand,
) -> SqliteResult<()> {
    let feed_pk = feed::resolve_pk(tx, &command.feed_url).await?;
    let last_http_status = command
        .last
        .http_status
        .map(|status| i64::from(status.as_u16()));
    let last_error_kind = command.last.error.map(|error| error.kind.to_string());
    let failure_streak = encode_u64(command.health.failure_streak.value(), "failure streak")?;

    sqlx::query(
        r#"
            INSERT INTO crawl_state (
                feed_pk,
                last_started_at,
                last_finished_at,
                last_http_status,
                last_error_kind,
                failure_streak,
                retry_after,
                etag,
                last_modified
            )
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(feed_pk) DO UPDATE SET
                last_started_at = excluded.last_started_at,
                last_finished_at = excluded.last_finished_at,
                last_http_status = excluded.last_http_status,
                last_error_kind = excluded.last_error_kind,
                failure_streak = excluded.failure_streak,
                retry_after = excluded.retry_after,
                etag = excluded.etag,
                last_modified = excluded.last_modified
            "#,
    )
    .bind(feed_pk)
    .bind(command.last.started_at)
    .bind(command.last.finished_at)
    .bind(last_http_status)
    .bind(last_error_kind)
    .bind(failure_streak)
    .bind(command.last.retry_after)
    .bind(command.conditional.etag.as_deref())
    .bind(command.conditional.last_modified.as_deref())
    .execute(&mut **tx)
    .await?;

    Ok(())
}

fn encode_u64(value: u64, field: &'static str) -> SqliteResult<i64> {
    i64::try_from(value)
        .map_err(|_| SqliteError::decode_message(format!("{field} exceeds SQLite INTEGER range")))
}

impl CrawlStateDb for SqliteRegistryTx<'_> {
    async fn upsert_crawl_state(
        &mut self,
        command: UpsertCrawlStateCommand,
    ) -> RegistryDbResult<()> {
        upsert(&mut self.tx, command).await.db()
    }
}

#[cfg(test)]
mod tests;
