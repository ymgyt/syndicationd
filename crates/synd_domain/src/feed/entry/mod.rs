use std::collections::BTreeSet;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use super::{FeedId, Link, LinkTarget, Person, Title};
use crate::entity::Update;

mod id;

pub use id::{EmptyOriginalEntryId, EntryId, EntryIdError, InvalidEntryId, OriginalEntryId};

/// An article with a stable position determined when first observed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Entry {
    #[serde(flatten)]
    ctx: EntryContext,
    #[serde(flatten)]
    inner: EntryInner,
}

/// Identity and ordering assigned by synd when the article is first observed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EntryContext {
    pub id: EntryId,
    pub feed_id: FeedId,
    pub order_time: OrderTime,
}

/// The timestamp that fixes an article's position when first observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub struct OrderTime(Timestamp);

impl OrderTime {
    /// Prefer publication time, then update time, then the first observation.
    pub fn resolve(inner: &EntryInner, observed_at: Timestamp) -> Self {
        Self(
            inner
                .published_at
                .or(inner.updated_at)
                .unwrap_or(observed_at),
        )
    }

    /// The caller must supply the ordering time originally assigned to this article.
    pub fn new_unchecked(timestamp: Timestamp) -> Self {
        Self(timestamp)
    }
}

/// Article fields available from a single feed observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryInner {
    pub original_id: Option<OriginalEntryId>,
    pub title: Option<Title>,
    pub published_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub authors: Vec<Person>,
    pub links: Vec<Link>,
    pub summary: Option<Content>,
    pub content: Option<Content>,
    pub categories: BTreeSet<Category>,
}

/// An article body or summary as parsed, before conversion for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Content {
    pub content_type: String,
    /// Inline data, which may contain markup or Base64 depending on the media type.
    pub body: Option<String>,
    pub src: Option<Link>,
}

/// Converts one inline body to plain text, returning None if it has no readable text.
pub trait ExcerptGenerator {
    /// A readable body yields an empty string if its first grapheme exceeds the width.
    fn generate(&self, content: &Content, max_unicode_width: usize) -> Option<String>;
}

/// A category assigned to an article by its publisher.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Category {
    #[serde(deserialize_with = "Category::deserialize_term")]
    term: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl Category {
    pub fn new(
        term: String,
        scheme: Option<String>,
        label: Option<String>,
    ) -> Result<Self, EmptyCategoryTerm> {
        Ok(Self {
            term: Self::validate_term(term)?,
            scheme,
            label,
        })
    }

    pub fn term(&self) -> &str {
        &self.term
    }

    fn validate_term(term: String) -> Result<String, EmptyCategoryTerm> {
        if term.is_empty() {
            return Err(EmptyCategoryTerm);
        }
        Ok(term)
    }

    fn deserialize_term<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        Self::validate_term(String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("category term must not be empty")]
pub struct EmptyCategoryTerm;

impl Entry {
    /// Uses the identity and ordering already established for this article.
    pub fn new(ctx: EntryContext, inner: EntryInner) -> Self {
        Self { ctx, inner }
    }

    pub fn into_parts(self) -> (EntryContext, EntryInner) {
        (self.ctx, self.inner)
    }

    /// Applies a later observation of the same article, preserving its ID and ordering time.
    pub fn update(&mut self, inner: EntryInner) -> Update<()> {
        if self.inner == inner {
            return Update::Unchanged;
        }
        self.inner = inner;
        Update::Changed(())
    }

    pub fn id(&self) -> &EntryId {
        &self.ctx.id
    }

    pub fn feed_id(&self) -> FeedId {
        self.ctx.feed_id
    }

    pub fn original_id(&self) -> Option<&OriginalEntryId> {
        self.inner.original_id.as_ref()
    }

    pub fn order_time(&self) -> Timestamp {
        self.ctx.order_time.0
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
        self.inner.website_url()
    }

    pub fn summary(&self) -> Option<&Content> {
        self.inner.summary.as_ref()
    }

    pub fn content(&self) -> Option<&Content> {
        self.inner.content.as_ref()
    }

    /// Prefer the publisher's summary, falling back to the article body.
    pub fn excerpt(
        &self,
        generator: &impl ExcerptGenerator,
        max_unicode_width: usize,
    ) -> Option<String> {
        [self.summary(), self.content()]
            .into_iter()
            .flatten()
            .find_map(|part| generator.generate(part, max_unicode_width))
    }

    pub fn categories(&self) -> &BTreeSet<Category> {
        &self.inner.categories
    }
}

impl EntryInner {
    fn website_url(&self) -> Option<&str> {
        let mut fallback = None;
        for link in &self.links {
            let href = link.href.trim();
            if href.is_empty()
                || matches!(
                    link.target,
                    Some(LinkTarget::Comments | LinkTarget::CommentsFeed)
                )
            {
                continue;
            }
            match link.rel.as_deref() {
                Some("alternate") => return Some(href),
                None if link.media_type.is_none() && fallback.is_none() => {
                    fallback = Some(href);
                }
                _ => {}
            }
        }
        fallback
    }
}
