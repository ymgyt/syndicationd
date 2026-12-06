use std::collections::HashSet;

use synd_feed::entry::{EntryId, SyndEntry};
use toasty::{Json, stmt::in_list};

use super::{
    Transaction,
    model::{self, Entry, Feed, FeedEntry, FeedPk, FeedSnapshot},
};
use crate::{
    RegistryDbResult,
    entry::{Changes, Entries},
    feed::FeedUpdate,
};

// Bound the number of SQLite bind parameters per statement.
const CHUNK_SIZE: usize = 500;

impl Transaction<'_> {
    pub(crate) async fn find_entries(&mut self, ids: &[EntryId]) -> RegistryDbResult<Entries> {
        let mut entries = Vec::new();
        for ids in ids.chunks(CHUNK_SIZE) {
            let ids = ids.iter().map(EntryId::as_str).collect::<Vec<_>>();
            let rows = Entry::filter(in_list(Entry::fields().id(), ids))
                .exec(&mut self.inner)
                .await?;
            for row in rows {
                entries.push(SyndEntry::try_from(row)?);
            }
        }
        Ok(entries.into_iter().collect())
    }

    pub(crate) async fn apply_feed_update(&mut self, update: &FeedUpdate) -> RegistryDbResult<()> {
        let feed_pk = Feed::filter_by_url(model::FeedUrl::from(&update.source().feed_url))
            .select(Feed::fields().pk())
            .one()
            .exec(&mut self.inner)
            .await?;

        // A permanent input error is skipped by the worker. Roll back this feed's
        // writes before it processes the next input in the same transaction.
        let mut tx = Transaction {
            inner: self.inner.transaction().await?,
        };
        tx.save_feed_snapshot(feed_pk, update).await?;
        tx.save_entry_changes(feed_pk, update.entry_changes())
            .await?;
        tx.sync_feed_membership(feed_pk, update).await?;
        tx.inner.commit().await?;
        Ok(())
    }

    async fn save_feed_snapshot(
        &mut self,
        feed_pk: FeedPk,
        update: &FeedUpdate,
    ) -> RegistryDbResult<()> {
        FeedSnapshot::upsert_by_feed_pk(feed_pk)
            .meta(Json(update.meta().clone()))
            .body_blob_pk(update.source().body_blob.pk())
            .exec(&mut self.inner)
            .await?;
        Ok(())
    }

    async fn save_entry_changes(
        &mut self,
        feed_pk: FeedPk,
        changes: &Changes,
    ) -> RegistryDbResult<()> {
        for change in changes {
            let entry = change.entry();
            Entry::upsert_by_feed_pk_and_id(feed_pk, entry.entry().id().as_str())
                .document(Json(entry.entry().clone()))
                .on_create(|create| create.order_time(entry.order_key().as_datetime().to_rfc3339()))
                .exec(&mut self.inner)
                .await?;
        }
        Ok(())
    }

    async fn sync_feed_membership(
        &mut self,
        feed_pk: FeedPk,
        update: &FeedUpdate,
    ) -> RegistryDbResult<()> {
        let members = FeedEntry::filter_by_feed_pk(feed_pk);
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
                insert = insert.with_item(|row| row.feed_pk(feed_pk).entry_id(id));
            }
            insert.exec(&mut self.inner).await?;
        }
        Ok(())
    }
}
