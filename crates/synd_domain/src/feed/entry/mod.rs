use std::collections::BTreeSet;

use jiff::Timestamp;
use thiserror::Error;

use super::{FeedId, Link, LinkTarget, Person, Title};
use crate::entity::Update;

mod id;

pub use id::{EmptyOriginalEntryId, EntryId, InvalidEntryId, OriginalEntryId};

/// An article with a stable position determined when first observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    inner: EntryInner,
    order_time: Timestamp,
}

/// Article fields available from a single feed observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryInner {
    pub id: EntryId,
    pub feed_id: FeedId,
    pub original_id: Option<OriginalEntryId>,
    pub title: Option<Title>,
    pub published_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub authors: Vec<Person>,
    pub links: Vec<Link>,
    /// Plain text with line breaks preserved.
    pub summary: Option<String>,
    /// Inline content as plain text with line breaks preserved.
    pub content: Option<String>,
    pub categories: BTreeSet<Category>,
}

/// A category assigned to an article by its publisher.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Category {
    term: String,
    pub scheme: Option<String>,
    pub label: Option<String>,
}

impl Category {
    pub fn new(
        term: String,
        scheme: Option<String>,
        label: Option<String>,
    ) -> Result<Self, EmptyCategoryTerm> {
        if term.is_empty() {
            return Err(EmptyCategoryTerm);
        }
        Ok(Self {
            term,
            scheme,
            label,
        })
    }

    pub fn term(&self) -> &str {
        &self.term
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("category term must not be empty")]
pub struct EmptyCategoryTerm;

impl Entry {
    pub fn new(inner: EntryInner, observed_at: Timestamp) -> Self {
        let order_time = inner
            .published_at
            .or(inner.updated_at)
            .unwrap_or(observed_at);
        Self { inner, order_time }
    }

    /// Applies a later observation while preserving the original ordering time.
    pub fn update(mut self, inner: EntryInner) -> Result<Update<Self>, EntryIdMismatch> {
        if self.inner.id != inner.id || self.inner.feed_id != inner.feed_id {
            return Err(EntryIdMismatch);
        }
        if self.inner == inner {
            return Ok(Update::Unchanged(self));
        }
        self.inner = inner;
        Ok(Update::Changed(self))
    }

    pub fn id(&self) -> &EntryId {
        &self.inner.id
    }

    pub fn feed_id(&self) -> FeedId {
        self.inner.feed_id
    }

    pub fn original_id(&self) -> Option<&OriginalEntryId> {
        self.inner.original_id.as_ref()
    }

    pub fn order_time(&self) -> Timestamp {
        self.order_time
    }

    pub fn title(&self) -> Option<&Title> {
        self.inner.title.as_ref()
    }

    pub fn published_at(&self) -> Option<Timestamp> {
        self.inner.published_at
    }

    pub fn updated_at(&self) -> Option<Timestamp> {
        self.inner.updated_at
    }

    pub fn authors(&self) -> &[Person] {
        &self.inner.authors
    }

    pub fn links(&self) -> &[Link] {
        &self.inner.links
    }

    /// Prefer an alternate link, then an untyped article link from RSS or JSON Feed.
    pub fn website_url(&self) -> Option<&str> {
        let mut fallback = None;
        for link in self.links() {
            if matches!(
                link.target,
                Some(LinkTarget::Comments | LinkTarget::CommentsFeed)
            ) {
                continue;
            }
            match link.rel.as_deref() {
                Some("alternate") => return Some(&link.href),
                None if link.media_type.is_none() && fallback.is_none() => {
                    fallback = Some(link.href.as_str());
                }
                _ => {}
            }
        }
        fallback
    }

    pub fn summary(&self) -> Option<&str> {
        self.inner.summary.as_deref()
    }

    pub fn content(&self) -> Option<&str> {
        self.inner.content.as_deref()
    }

    pub fn categories(&self) -> &BTreeSet<Category> {
        &self.inner.categories
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("entry ID or feed ID differs from the existing entry")]
pub struct EntryIdMismatch;
