use chrono::{DateTime, Utc};
use toasty::Json;

use crate::{
    FeedRegistryError, RegistryDbError, RegistryDbResult,
    db::model::{self, AsDb, EventJournalEntry, db_timestamp},
    event::{Event, EventJournalAppend, EventType},
    timeline::{Timeline, TimelineId},
};

/// Registry operations backed by the shared Toasty connection pool.
#[derive(Clone)]
pub(crate) struct Db {
    pub(super) inner: toasty::Db,
}

impl Db {
    pub(crate) async fn with_tx<T, E>(
        &self,
        operation: impl AsyncFnOnce(&mut Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<RegistryDbError>,
    {
        let mut db = self.inner.clone();
        let mut tx = Transaction {
            inner: db.transaction().await.map_err(RegistryDbError::from)?,
        };
        let result = operation(&mut tx).await?;
        tx.inner.commit().await.map_err(RegistryDbError::from)?;
        Ok(result)
    }
}

/// Registry operations that share a single Toasty transaction.
pub(crate) struct Transaction<'db> {
    pub(super) inner: toasty::Transaction<'db>,
}

impl Transaction<'_> {
    pub(crate) async fn find_timeline(
        &mut self,
        id: TimelineId,
    ) -> RegistryDbResult<Option<Timeline>> {
        model::Timeline::find(&mut self.inner, id).await
    }

    pub(crate) async fn insert_timeline(
        &mut self,
        timeline: &Timeline,
    ) -> Result<(), FeedRegistryError> {
        model::Timeline::create()
            .id(timeline.id.as_db())
            .subscriber_id(timeline.subscriber_id.as_db())
            .name(timeline.name.as_db())
            .filter_expression(timeline.filter.expression.as_str())
            .last_seq(timeline.last_seq)
            .deleted_at(timeline.deleted_at.map(db_timestamp).transpose()?)
            .exec(&mut self.inner)
            .await
            .map_err(|err| FeedRegistryError::from_timeline_write(err, &timeline.name))?;
        Ok(())
    }

    pub(crate) async fn save_timeline(
        &mut self,
        timeline: &Timeline,
    ) -> Result<(), FeedRegistryError> {
        model::Timeline::update_by_id(timeline.id.as_db())
            .name(timeline.name.as_db())
            .filter_expression(timeline.filter.expression.as_str())
            .deleted_at(timeline.deleted_at.map(db_timestamp).transpose()?)
            .exec(&mut self.inner)
            .await
            .map_err(|err| FeedRegistryError::from_timeline_write(err, &timeline.name))
    }
}

impl EventJournalAppend for Transaction<'_> {
    async fn append_event(
        &mut self,
        event: Event,
        occurred_at: DateTime<Utc>,
    ) -> RegistryDbResult<EventType> {
        let event_type = event.event_type();
        EventJournalEntry::create()
            .occurred_at(db_timestamp(occurred_at)?)
            .payload(Json(event))
            .exec(&mut self.inner)
            .await?;
        Ok(event_type)
    }
}
