use std::collections::{HashMap, HashSet};

use domain::{EntryId, feed::FeedUrl};
use toasty::{Json, stmt::in_list};

use super::{
    CHUNK_SIZE, Transaction,
    model::{AsDb, Entry, Feed, FeedEntry, FeedId},
};
use crate::{
    RegistryDbError, RegistryDbResult,
    entry::Changes,
    feed::{self, FeedUpdate},
};

impl Transaction<'_> {
    pub(crate) async fn get_feed_url(&mut self, id: feed::FeedId) -> RegistryDbResult<FeedUrl> {
        let url = Feed::filter_by_id(id.as_db())
            .select(Feed::fields().url())
            .one()
            .exec(&mut self.inner)
            .await?;
        FeedUrl::parse(&url).map_err(RegistryDbError::permanent)
    }

    pub(crate) async fn find_feed_id(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<feed::FeedId>> {
        Ok(Feed::filter_by_url(url.as_str())
            .select(Feed::fields().id())
            .first()
            .exec(&mut self.inner)
            .await?
            .map(Into::into))
    }

    pub(crate) async fn find_feed_ids(
        &mut self,
        urls: &[FeedUrl],
    ) -> RegistryDbResult<HashSet<feed::FeedId>> {
        if urls.is_empty() {
            return Ok(HashSet::new());
        }
        let ids = Feed::for_urls(urls)
            .select(Feed::fields().id())
            .exec(&mut self.inner)
            .await?;
        Ok(ids.into_iter().map(feed::FeedId::from).collect())
    }

    pub(crate) async fn find_feed_by_url(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Option<feed::Feed>> {
        Ok(Feed::filter_by_url(url.as_str())
            .first()
            .exec(&mut self.inner)
            .await?
            .map(Into::into))
    }

    pub(crate) async fn find_entries(
        &mut self,
        ids: &[EntryId],
    ) -> RegistryDbResult<HashMap<EntryId, domain::Entry>> {
        let mut entries = HashMap::with_capacity(ids.len());
        for ids in ids.chunks(CHUNK_SIZE) {
            let rows = Entry::for_ids(ids).exec(&mut self.inner).await?;
            for row in rows {
                let entry = domain::Entry::try_from(row)?;
                entries.insert(*entry.id(), entry);
            }
        }
        Ok(entries)
    }

    pub(crate) async fn apply_feed_update(&mut self, update: FeedUpdate) -> RegistryDbResult<()> {
        let feed_id = update.feed_id.as_db();
        Feed::upsert_by_id(feed_id)
            .url(update.inner.url.as_str())
            .inner(Json(update.inner))
            .body_blob_pk(update.source.body_blob.pk())
            .exec(&mut self.inner)
            .await?;
        self.upsert_entry_changes(update.entry_changes).await?;
        self.sync_feed_membership(feed_id, &update.membership, &update.preserve_membership)
            .await
    }

    async fn upsert_entry_changes(&mut self, changes: Changes) -> RegistryDbResult<()> {
        for entry in changes.into_entries() {
            let order_time = entry.order_time();
            let (ctx, inner) = entry.into_parts();
            Entry::upsert_by_feed_id_and_id(ctx.feed_id.as_db(), ctx.id.to_string())
                .document(Json(inner))
                .on_create(|create| create.order_time(order_time))
                .exec(&mut self.inner)
                .await?;
        }
        Ok(())
    }

    async fn sync_feed_membership(
        &mut self,
        feed_id: FeedId,
        membership: &[EntryId],
        preserve_membership: &HashSet<EntryId>,
    ) -> RegistryDbResult<()> {
        let members = FeedEntry::filter_by_feed_id(feed_id);
        let mut obsolete = members
            .clone()
            .select(FeedEntry::fields().entry_id())
            .exec(&mut self.inner)
            .await?
            .into_iter()
            .map(|id| id.parse::<EntryId>())
            .collect::<Result<HashSet<_>, _>>()
            .map_err(RegistryDbError::permanent)?;
        let mut added = Vec::new();
        for id in membership {
            if !obsolete.remove(id) {
                added.push(*id);
            }
        }
        for id in preserve_membership {
            obsolete.remove(id);
        }

        let removed: Vec<_> = obsolete.into_iter().collect();
        for ids in removed.chunks(CHUNK_SIZE) {
            members
                .clone()
                .filter(in_list(
                    FeedEntry::fields().entry_id(),
                    ids.iter().map(ToString::to_string).collect::<Vec<_>>(),
                ))
                .delete()
                .exec(&mut self.inner)
                .await?;
        }
        for ids in added.chunks(CHUNK_SIZE) {
            let mut insert = FeedEntry::create_many();
            for &id in ids {
                insert = insert.with_item(|row| row.feed_id(feed_id).entry_id(id.to_string()));
            }
            insert.exec(&mut self.inner).await?;
        }
        Ok(())
    }
}
