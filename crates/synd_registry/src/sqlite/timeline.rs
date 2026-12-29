use std::ops::RangeInclusive;

use synd_feed::{entry::EntryId, types::FeedUrl};
use toasty::stmt::{IntoExpr, in_list};
use tracing::warn;

use super::{
    CHUNK_SIZE, Transaction,
    model::{
        self, AsDb, Entry, Feed, FeedEntry, FeedSubscription, Timeline, TimelineEntry, db_timestamp,
    },
};
use crate::{
    FeedRegistryError, RegistryDbError, RegistryDbResult,
    query::TimelinesQuery,
    sqlite::codec::decode_stored_entry,
    subscription::{SubscriberId, SubscriptionKey},
    timeline::{
        self, EntryMemberships, FilterContext, FilterContexts, MembershipChange, SelectionEntries,
        TimelineId,
    },
};

impl Transaction<'_> {
    pub(crate) async fn find_timeline(
        &mut self,
        id: TimelineId,
    ) -> RegistryDbResult<Option<timeline::Timeline>> {
        Timeline::find(&mut self.inner, id).await
    }

    pub(crate) async fn insert_timeline(
        &mut self,
        timeline: &timeline::Timeline,
    ) -> Result<(), FeedRegistryError> {
        Timeline::create()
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
        timeline: &timeline::Timeline,
    ) -> Result<(), FeedRegistryError> {
        Timeline::update_by_id(timeline.id.as_db())
            .name(timeline.name.as_db())
            .filter_expression(timeline.filter.expression.as_str())
            .deleted_at(timeline.deleted_at.map(db_timestamp).transpose()?)
            .exec(&mut self.inner)
            .await
            .map_err(|err| FeedRegistryError::from_timeline_write(err, &timeline.name))
    }

    pub(crate) async fn list_timelines(
        &mut self,
        query: TimelinesQuery,
    ) -> RegistryDbResult<Vec<timeline::Timeline>> {
        Timeline::list(&mut self.inner, query.subscriber_id.as_db()).await
    }

    pub(crate) async fn all_timelines(&mut self) -> RegistryDbResult<Vec<timeline::Timeline>> {
        let active = Timeline::active()
            .order_by(Timeline::fields().subscriber_id().asc())
            .order_by(Timeline::fields().id().asc());
        match active.clone().exec(&mut self.inner).await {
            Ok(rows) => return Ok(rows.into_iter().map(Into::into).collect()),
            Err(error) if error.is_type_conversion() => {}
            Err(error) => return Err(error.into()),
        }

        // Isolate a malformed stored timeline so other subscribers still receive updates.
        let mut timelines = Vec::new();
        for offset in 0.. {
            match active
                .clone()
                .limit(1)
                .offset(offset)
                .first()
                .exec(&mut self.inner)
                .await
            {
                Ok(Some(row)) => timelines.push(row.into()),
                Ok(None) => break,
                Err(error) if error.is_type_conversion() => {
                    warn!(%error, "skipping invalid stored timeline");
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(timelines)
    }

    pub(crate) async fn subscribed_entry_ids(
        &mut self,
        subscriber_id: &SubscriberId,
    ) -> RegistryDbResult<Vec<(FeedUrl, EntryId)>> {
        let feeds = FeedSubscription::filter(
            FeedSubscription::fields()
                .subscriber_id()
                .eq(subscriber_id.as_str()),
        )
        .select(FeedSubscription::fields().feed_id());
        let rows = Entry::filter(Entry::fields().feed_id().in_query(feeds))
            .order_by(Entry::fields().feed().url().asc())
            .order_by(Entry::fields().id().asc())
            .select((Entry::fields().feed().url(), Entry::fields().id()))
            .exec(&mut self.inner)
            .await?;
        rows.into_iter()
            .map(|(url, id)| {
                Ok((
                    FeedUrl::try_from(url).map_err(RegistryDbError::permanent)?,
                    EntryId::parse(id).map_err(RegistryDbError::permanent)?,
                ))
            })
            .collect()
    }

    pub(crate) async fn snapshot_entry_ids(
        &mut self,
        url: &FeedUrl,
    ) -> RegistryDbResult<Vec<EntryId>> {
        Feed::filter_by_url(model::FeedUrl::from(url))
            .memberships()
            .order_by(FeedEntry::fields().entry_id().asc())
            .select(FeedEntry::fields().entry_id())
            .exec(&mut self.inner)
            .await?
            .into_iter()
            .map(|id| EntryId::parse(id).map_err(RegistryDbError::permanent))
            .collect()
    }

    pub(crate) async fn find_filter_contexts(
        &mut self,
        urls: &[FeedUrl],
    ) -> RegistryDbResult<FilterContexts> {
        type S = model::view::FeedSubscriptionView;
        let mut contexts = FilterContexts::new();
        for urls in urls.chunks(CHUNK_SIZE) {
            let urls = urls.iter().map(model::FeedUrl::from).collect::<Vec<_>>();
            // Decode stored JSON per row so a bad subscription only skips its own context.
            let rows = S::filter(in_list(S::fields().feed_url(), urls))
                .select((
                    S::fields().feed_url(),
                    S::fields().subscriber_id(),
                    S::fields().labels().into_expr().cast::<String>(),
                ))
                .exec(&mut self.inner)
                .await?;
            for (url, subscriber, json) in rows {
                let url = FeedUrl::try_from(url).map_err(RegistryDbError::permanent)?;
                match serde_json::from_str(&json) {
                    Ok(labels) => {
                        contexts
                            .entry(url)
                            .or_default()
                            .insert(SubscriberId::new(subscriber), FilterContext { labels });
                    }
                    Err(error) => {
                        warn!(%error, feed_url = %url, subscriber_id = %subscriber, "skipping invalid subscription labels");
                    }
                }
            }
        }
        Ok(contexts)
    }

    pub(crate) async fn find_selection_entries(
        &mut self,
        ids: &[EntryId],
    ) -> RegistryDbResult<SelectionEntries> {
        let mut entries = SelectionEntries::new();
        for ids in ids.chunks(CHUNK_SIZE) {
            // Decode each document independently and check its ID against the catalog.
            let rows = Entry::for_ids(ids)
                .select((
                    Entry::fields().feed().url(),
                    Entry::fields().id(),
                    Entry::fields().document().into_expr().cast::<String>(),
                ))
                .exec(&mut self.inner)
                .await?;
            for (url, id, json) in rows {
                let url = FeedUrl::try_from(url).map_err(RegistryDbError::permanent)?;
                match decode_stored_entry(&id, &json) {
                    Ok(entry) => {
                        entries.insert(entry.id().clone(), (url, entry));
                    }
                    Err(error) => warn!(%error, entry_id = id, "skipping invalid entry"),
                }
            }
        }
        Ok(entries)
    }

    pub(crate) async fn find_entry_memberships(
        &mut self,
        ids: &[EntryId],
    ) -> RegistryDbResult<EntryMemberships> {
        let mut memberships = EntryMemberships::new();
        for ids in ids.chunks(CHUNK_SIZE) {
            let ids = ids.iter().map(EntryId::as_str).collect::<Vec<_>>();
            let rows = TimelineEntry::filter(in_list(TimelineEntry::fields().entry_id(), ids))
                .filter(TimelineEntry::fields().deleted().eq(false))
                .select((
                    TimelineEntry::fields().entry_id(),
                    TimelineEntry::fields().timeline_id(),
                ))
                .exec(&mut self.inner)
                .await?;
            for (id, timeline) in rows {
                memberships
                    .entry(EntryId::parse(id).map_err(RegistryDbError::permanent)?)
                    .or_default()
                    .insert(timeline.into());
            }
        }
        Ok(memberships)
    }

    pub(crate) async fn apply_membership_changes(
        &mut self,
        entry_id: &EntryId,
        changes: &[MembershipChange],
    ) -> RegistryDbResult<()> {
        let order_time = Entry::filter_by_id(entry_id.as_str())
            .select(Entry::fields().order_time())
            .one()
            .exec(&mut self.inner)
            .await?;
        // A skipped entry must leave every affected timeline at its previous sequence.
        let mut tx = Transaction {
            inner: self.inner.transaction().await?,
        };
        for change in changes {
            let (timeline, deleted) = match *change {
                MembershipChange::Upsert(id) => (id, false),
                MembershipChange::Remove(id) => (id, true),
            };
            let seq = *tx.reserve_timeline_seqs(timeline, 1).await?.start();
            TimelineEntry::upsert_by_timeline_id_and_entry_id(timeline.as_db(), entry_id.as_str())
                .seq(seq)
                .deleted(deleted)
                .on_create(|row| row.order_time(order_time.as_str()))
                .exec(&mut tx.inner)
                .await?;
        }
        tx.inner.commit().await?;
        Ok(())
    }

    /// Reserves a contiguous range under the worker's immediate write transaction.
    async fn reserve_timeline_seqs(
        &mut self,
        id: TimelineId,
        count: usize,
    ) -> RegistryDbResult<RangeInclusive<i64>> {
        let id = id.as_db();
        let previous = Timeline::filter_by_id(id)
            .select(Timeline::fields().last_seq())
            .one()
            .exec(&mut self.inner)
            .await?;
        let end = previous
            .checked_add_unsigned(count as u64)
            .ok_or_else(|| RegistryDbError::invariant("timeline sequence overflow"))?;
        Timeline::update_by_id(id)
            .last_seq(end)
            .exec(&mut self.inner)
            .await?;
        Ok(previous + 1..=end)
    }

    pub(crate) async fn apply_feed_unsubscribed(
        &mut self,
        subscription: &SubscriptionKey,
    ) -> RegistryDbResult<Vec<TimelineId>> {
        let timelines = Timeline::active()
            .filter(
                Timeline::fields()
                    .subscriber_id()
                    .eq(subscription.subscriber_id.as_db()),
            )
            .select(Timeline::fields().id())
            .exec(&mut self.inner)
            .await?;
        let mut tx = Transaction {
            inner: self.inner.transaction().await?,
        };
        let mut changed = Vec::new();
        for timeline in timelines {
            let ids = TimelineEntry::filter_by_timeline_id(timeline)
                .filter(TimelineEntry::fields().deleted().eq(false))
                .filter(
                    TimelineEntry::fields()
                        .entry()
                        .feed()
                        .url()
                        .eq(model::FeedUrl::from(&subscription.feed_url)),
                )
                .order_by(TimelineEntry::fields().entry_id().asc())
                .select(TimelineEntry::fields().entry_id())
                .exec(&mut tx.inner)
                .await?;
            if ids.is_empty() {
                continue;
            }
            let id = timeline.into();
            let mut seqs = tx.reserve_timeline_seqs(id, ids.len()).await?;
            for entries in ids.chunks(CHUNK_SIZE) {
                let updates = entries
                    .iter()
                    .zip(&mut seqs)
                    .map(|(entry, seq)| {
                        TimelineEntry::update_by_timeline_id_and_entry_id(timeline, entry.as_str())
                            .seq(seq)
                            .deleted(true)
                    })
                    .collect::<Vec<_>>();
                toasty::batch(updates).exec(&mut tx.inner).await?;
            }
            changed.push(id);
        }
        tx.inner.commit().await?;
        Ok(changed)
    }

    pub(crate) async fn hard_delete_timeline(&mut self, id: TimelineId) -> RegistryDbResult<()> {
        let deleted =
            Timeline::filter_by_id(id.as_db()).filter(Timeline::fields().deleted_at().is_some());
        TimelineEntry::filter(
            TimelineEntry::fields()
                .timeline_id()
                .in_query(deleted.clone().select(Timeline::fields().id())),
        )
        .delete()
        .exec(&mut self.inner)
        .await?;
        deleted.delete().exec(&mut self.inner).await?;
        Ok(())
    }
}
