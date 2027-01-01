use std::{iter::FromIterator, slice};

use domain::{
    Entry, EntryId, FeedId,
    entity::Update,
    feed::entry::{EntryContext, EntryInner, OrderTime},
};
use jiff::Timestamp;

use crate::feed::FeedUpdateError;

/// A persisted entry transition decided from one feed observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Discovered(Entry),
    Changed(Entry),
}

impl Change {
    /// Returns the resulting entry state carried by this change.
    pub fn entry(&self) -> &Entry {
        match self {
            Self::Discovered(entry) | Self::Changed(entry) => entry,
        }
    }
}

/// Result of comparing an observation with the stored article.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum EntryChange {
    Discovered { id: EntryId, inner: EntryInner },
    Unchanged(EntryId),
    Changed(Entry),
}

impl EntryChange {
    pub(crate) fn determine(
        current: Option<Entry>,
        id: EntryId,
        inner: EntryInner,
    ) -> Result<Self, FeedUpdateError> {
        let Some(mut entry) = current else {
            return Ok(Self::Discovered { id, inner });
        };
        if *entry.id() != id {
            return Err(FeedUpdateError::EntryIdMismatch);
        }
        Ok(match entry.update(inner) {
            Update::Unchanged => Self::Unchanged(id),
            Update::Changed(()) => Self::Changed(entry),
        })
    }

    pub(crate) fn entry_id(&self) -> EntryId {
        match self {
            Self::Discovered { id, .. } | Self::Unchanged(id) => *id,
            Self::Changed(entry) => *entry.id(),
        }
    }

    pub(crate) fn into_write(self, feed_id: FeedId, seen_at: Timestamp) -> Option<Change> {
        match self {
            Self::Unchanged(_) => None,
            Self::Discovered { id, inner } => {
                let ctx = EntryContext {
                    id,
                    feed_id,
                    order_time: OrderTime::resolve(&inner, seen_at),
                };
                Some(Change::Discovered(Entry::new(ctx, inner)))
            }
            Self::Changed(entry) => Some(Change::Changed(entry)),
        }
    }
}

/// Entry transitions produced by one accepted feed observation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    changes: Vec<Change>,
}

impl FromIterator<Change> for Changes {
    fn from_iter<T>(changes: T) -> Self
    where
        T: IntoIterator<Item = Change>,
    {
        Self {
            changes: changes.into_iter().collect(),
        }
    }
}

impl Changes {
    pub(crate) fn into_entries(self) -> impl Iterator<Item = Entry> {
        self.changes.into_iter().map(|change| match change {
            Change::Discovered(entry) | Change::Changed(entry) => entry,
        })
    }

    pub fn iter(&self) -> slice::Iter<'_, Change> {
        self.changes.iter()
    }
}

impl<'a> IntoIterator for &'a Changes {
    type Item = &'a Change;
    type IntoIter = slice::Iter<'a, Change>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use domain::feed::entry::Body;

    use super::*;

    fn observation() -> EntryInner {
        EntryInner {
            original_id: None,
            title: Some("Original".parse().unwrap()),
            published_at: None,
            updated_at: None,
            authors: vec![],
            links: vec![],
            body: Body::default(),
            categories: BTreeSet::new(),
        }
    }

    #[test]
    fn discovered_entry_keeps_its_id_and_uses_publication_time() {
        let feed_id = FeedId::generate();
        let mut inner = observation();
        let id = EntryId::generate(feed_id, &inner).unwrap();
        inner.title = Some("Normalized".parse().unwrap());
        inner.published_at = Some(time("2026-07-18T12:00:00Z"));

        let change = EntryChange::determine(None, id, inner.clone())
            .unwrap()
            .into_write(feed_id, time("2026-07-20T12:00:00Z"));

        let Some(Change::Discovered(entry)) = change else {
            panic!("expected a discovered entry");
        };
        assert_eq!(*entry.id(), id);
        assert_eq!(entry.feed_id(), feed_id);
        assert_eq!(entry.order_time(), inner.published_at.unwrap());
    }

    fn stored_entry() -> Entry {
        let feed_id = FeedId::generate();
        let inner = observation();
        let ctx = EntryContext {
            id: EntryId::generate(feed_id, &inner).unwrap(),
            feed_id,
            order_time: OrderTime::resolve(&inner, time("2026-07-18T12:00:00Z")),
        };
        Entry::new(ctx, inner)
    }

    #[test]
    fn changed_entry_preserves_its_current_order_time() {
        let current = stored_entry();
        let mut inner = observation();
        inner.updated_at = Some(time("2026-07-21T12:00:00Z"));
        let change = EntryChange::determine(Some(current.clone()), *current.id(), inner.clone())
            .unwrap()
            .into_write(current.feed_id(), time("2026-07-21T12:00:00Z"));

        let Some(Change::Changed(entry)) = change else {
            panic!("expected a changed entry");
        };
        assert_eq!(entry.updated_at(), inner.updated_at);
        assert_eq!(entry.order_time(), current.order_time());
    }

    #[test]
    fn unchanged_entry_produces_no_change() {
        let current = stored_entry();
        let change =
            EntryChange::determine(Some(current.clone()), *current.id(), observation()).unwrap();
        assert_eq!(change.entry_id(), *current.id());
        assert_eq!(
            change.into_write(current.feed_id(), current.order_time()),
            None
        );
    }

    fn time(value: &str) -> Timestamp {
        value.parse().unwrap()
    }
}
