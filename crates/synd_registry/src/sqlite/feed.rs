use std::collections::HashSet;

use synd_feed::entry::{EntryId, SyndEntry};
use synd_feed::types::FeedUrl;
use toasty::{Json, stmt::in_list};

use super::{
    CHUNK_SIZE, Transaction,
    model::{self, AsDb, Entry, Feed, FeedEntry, FeedId, FeedSnapshot},
};
use crate::{
    RegistryDbError, RegistryDbResult,
    entry::{Changes, Entries},
    feed::{self, FeedUpdate},
};

impl Transaction<'_> {
    #[cfg(test)]
    pub(crate) async fn seed_feed(
        &mut self,
        id: feed::FeedId,
        url: &FeedUrl,
    ) -> RegistryDbResult<()> {
        Feed::create()
            .id(id.as_db())
            .url(model::FeedUrl::from(url))
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(crate) async fn find_feed_id(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<feed::FeedId>> {
        Ok(Feed::filter_by_url(model::FeedUrl::from(url))
            .first()
            .exec(&mut self.inner)
            .await?
            .map(|row| row.id.into()))
    }

    pub(crate) async fn get_feed(&mut self, id: feed::FeedId) -> RegistryDbResult<feed::Feed> {
        let row = Feed::filter_by_id(id.as_db())
            .include(Feed::fields().snapshot())
            .first()
            .exec(&mut self.inner)
            .await?
            .ok_or_else(|| RegistryDbError::invariant(format!("missing feed {id}")))?;
        let meta = row
            .into_metadata()?
            .ok_or_else(|| RegistryDbError::invariant(format!("missing snapshot for feed {id}")))?;
        Ok(feed::Feed::restore(id, meta))
    }

    pub(crate) async fn insert_feed(&mut self, feed: &feed::Feed) -> RegistryDbResult<()> {
        Feed::create()
            .id(feed.id().as_db())
            .url(model::FeedUrl::from(feed.meta().url()))
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    pub(crate) async fn find_entries(&mut self, ids: &[EntryId]) -> RegistryDbResult<Entries> {
        let mut entries = Vec::new();
        for ids in ids.chunks(CHUNK_SIZE) {
            let rows = Entry::for_ids(ids).exec(&mut self.inner).await?;
            for row in rows {
                entries.push(SyndEntry::try_from(row)?);
            }
        }
        Ok(entries.into_iter().collect())
    }

    pub(crate) async fn apply_feed_update(&mut self, update: &FeedUpdate) -> RegistryDbResult<()> {
        let feed_id = update.feed_id().as_db();
        self.save_feed_snapshot(feed_id, update).await?;
        self.save_entry_changes(feed_id, update.entry_changes())
            .await?;
        self.sync_feed_membership(feed_id, update).await?;
        Ok(())
    }

    async fn save_feed_snapshot(
        &mut self,
        feed_id: FeedId,
        update: &FeedUpdate,
    ) -> RegistryDbResult<()> {
        FeedSnapshot::upsert_by_feed_id(feed_id)
            .meta(Json(update.meta().clone()))
            .body_blob_pk(update.source().body_blob.pk())
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    async fn save_entry_changes(
        &mut self,
        feed_id: FeedId,
        changes: &Changes,
    ) -> RegistryDbResult<()> {
        for change in changes {
            let entry = change.entry();
            Entry::upsert_by_feed_id_and_id(feed_id, entry.entry().id().as_str())
                .document(Json(entry.entry().clone()))
                .on_create(|create| create.order_time(entry.order_key().as_datetime().to_rfc3339()))
                .exec(&mut self.inner)
                .await?;
        }
        Ok(())
    }

    async fn sync_feed_membership(
        &mut self,
        feed_id: FeedId,
        update: &FeedUpdate,
    ) -> RegistryDbResult<()> {
        let members = FeedEntry::filter_by_feed_id(feed_id);
        let existing = members
            .clone()
            .select(FeedEntry::fields().entry_id())
            .exec(&mut self.inner)
            .await?;
        let mut obsolete: HashSet<_> = existing.iter().map(String::as_str).collect();
        let mut added = Vec::new();
        for id in update.membership() {
            if !obsolete.remove(id.as_str()) {
                added.push(id.as_str());
            }
        }
        for id in update.preserve_membership() {
            obsolete.remove(id.as_str());
        }

        let removed: Vec<_> = obsolete.into_iter().collect();
        for ids in removed.chunks(CHUNK_SIZE) {
            members
                .clone()
                .filter(in_list(FeedEntry::fields().entry_id(), ids.to_vec()))
                .delete()
                .exec(&mut self.inner)
                .await?;
        }
        for ids in added.chunks(CHUNK_SIZE) {
            let mut insert = FeedEntry::create_many();
            for &id in ids {
                insert = insert.with_item(|row| row.feed_id(feed_id).entry_id(id));
            }
            insert.exec(&mut self.inner).await?;
        }
        Ok(())
    }
}
