use sqlx::{Sqlite, Transaction};
use synd_feed::types::FeedUrl;

use super::{
    SqliteRegistryTx, codec,
    error::{DecodeResultExt, IntoDbResult, SqliteResult},
};
use crate::{
    RegistryDbResult, SubscriberId, SubscriptionKey,
    crawl::target_list::{FeedSubscriptions, SubscriptionPolicy},
    db::SubscriptionDb,
};

async fn find_for_feed(
    tx: &mut Transaction<'_, Sqlite>,
    feed_url: &FeedUrl,
) -> SqliteResult<FeedSubscriptions> {
    let rows = sqlx::query_as::<_, FeedSubscriptionRow>(
        r#"
            SELECT
                s.subscriber_id AS subscriber_id,
                f.url AS feed_url,
                s.crawl_policy_json AS crawl_policy_json
            FROM feed_subscription AS s
            INNER JOIN feed AS f
                ON f.pk = s.feed_pk
            WHERE f.url = ?
            ORDER BY s.subscriber_id
            "#,
    )
    .bind(feed_url.as_str())
    .fetch_all(&mut **tx)
    .await?;

    let subscriptions = rows
        .into_iter()
        .map(FeedSubscriptionRow::into_policy)
        .collect::<SqliteResult<Vec<_>>>()?;

    Ok(FeedSubscriptions::new(feed_url.clone(), subscriptions))
}

#[derive(sqlx::FromRow)]
struct FeedSubscriptionRow {
    subscriber_id: String,
    feed_url: String,
    crawl_policy_json: String,
}

impl FeedSubscriptionRow {
    fn into_policy(self) -> SqliteResult<SubscriptionPolicy> {
        let subscription = SubscriptionKey::new(
            SubscriberId::new(self.subscriber_id),
            FeedUrl::parse(&self.feed_url).decode()?,
        );

        Ok(SubscriptionPolicy::new(
            subscription,
            codec::decode_crawl_policy_json(&self.crawl_policy_json)?,
        ))
    }
}

impl SubscriptionDb for SqliteRegistryTx<'_> {
    async fn find_feed_subscriptions(
        &mut self,
        feed_url: &FeedUrl,
    ) -> RegistryDbResult<FeedSubscriptions> {
        find_for_feed(&mut self.tx, feed_url).await.db()
    }
}
