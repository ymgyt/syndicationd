use std::collections::BTreeSet;

use serde::{Deserialize, Deserializer, Serialize};
use stdx::time::Time;
use thiserror::Error;

use super::{FeedId, Link, LinkTarget, Person, Title};
use crate::entity::Update;

mod id;

pub use id::{EmptyOriginalEntryId, EntryId, EntryIdError, InvalidEntryId, OriginalEntryId};

/// An article with a stable position determined when first observed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Entry<B = Body> {
    #[serde(flatten)]
    ctx: EntryContext,
    #[serde(flatten)]
    inner: EntryInner<B>,
}

/// Identity and ordering assigned by synd when the article is first observed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct EntryContext {
    pub id: EntryId,
    pub feed_id: FeedId,
    pub order_time: OrderTime,
}

/// The timestamp that fixes an article's position when first observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "jsonschema", schemars(extend("format" = "date-time")))]
pub struct OrderTime(#[cfg_attr(feature = "jsonschema", schemars(with = "String"))] Time);

impl OrderTime {
    /// Prefer publication time, then update time, then the first observation.
    pub fn resolve(inner: &EntryInner, observed_at: Time) -> Self {
        Self(
            inner
                .published_at
                .or(inner.updated_at)
                .unwrap_or(observed_at),
        )
    }

    /// The caller must supply the ordering time originally assigned to this article.
    pub fn new_unchecked(timestamp: Time) -> Self {
        Self(timestamp)
    }
}

/// Article fields available from a single feed observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct EntryInner<B = Body> {
    pub original_id: Option<OriginalEntryId>,
    pub title: Option<Title>,
    #[cfg_attr(feature = "jsonschema", schemars(with = "Option<String>", extend("format" = "date-time")))]
    pub published_at: Option<Time>,
    #[cfg_attr(feature = "jsonschema", schemars(with = "Option<String>", extend("format" = "date-time")))]
    pub updated_at: Option<Time>,
    pub authors: Vec<Person>,
    pub links: Vec<Link>,
    // Keep summary and content at the top level of stored documents and GraphQL responses.
    #[serde(flatten)]
    pub body: B,
    pub categories: BTreeSet<Category>,
}

/// The summary and content supplied by the publisher.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Body {
    pub summary: Option<Content>,
    pub content: Option<Content>,
}

impl Body {
    /// Prefer a readable summary, falling back to the article content.
    fn excerpt(&self, generator: &impl ExcerptGenerator) -> Excerpt {
        let excerpt = [self.summary.as_ref(), self.content.as_ref()]
            .into_iter()
            .flatten()
            .find_map(|part| generator.generate(part));
        Excerpt { excerpt }
    }
}

/// Plain text for display, absent when neither source contains readable text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Excerpt {
    pub excerpt: Option<String>,
}

/// An article body or summary as parsed, before conversion for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Content {
    pub content_type: String,
    /// Inline data, which may contain markup or Base64 depending on the media type.
    pub body: Option<String>,
    pub src: Option<Link>,
}

/// Converts one inline body to plain text, returning None if it has no readable text.
pub trait ExcerptGenerator {
    fn generate(&self, content: &Content) -> Option<String>;
}

/// A category assigned to an article by its publisher.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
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

    /// Applies a later observation of the same article, preserving its ID and ordering time.
    pub fn update(&mut self, inner: EntryInner) -> Update<()> {
        if self.inner == inner {
            return Update::Unchanged;
        }
        self.inner = inner;
        Update::Changed(())
    }

    pub fn summary(&self) -> Option<&Content> {
        self.inner.body.summary.as_ref()
    }

    pub fn content(&self) -> Option<&Content> {
        self.inner.body.content.as_ref()
    }

    /// Replaces the publisher's summary and content with a plain-text excerpt.
    pub fn map_excerpt(self, generator: &impl ExcerptGenerator) -> Entry<Excerpt> {
        self.map_body(|body| body.excerpt(generator))
    }
}

impl<B> Entry<B> {
    pub fn into_parts(self) -> (EntryContext, EntryInner<B>) {
        (self.ctx, self.inner)
    }

    /// Transforms only the body, preserving the article's identity, order and metadata.
    fn map_body<T>(self, f: impl FnOnce(B) -> T) -> Entry<T> {
        let inner = self.inner;
        Entry {
            ctx: self.ctx,
            inner: EntryInner {
                original_id: inner.original_id,
                title: inner.title,
                published_at: inner.published_at,
                updated_at: inner.updated_at,
                authors: inner.authors,
                links: inner.links,
                body: f(inner.body),
                categories: inner.categories,
            },
        }
    }

    pub fn body(&self) -> &B {
        &self.inner.body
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

    pub fn order_time(&self) -> Time {
        self.ctx.order_time.0
    }

    pub fn title(&self) -> Option<&Title> {
        self.inner.title.as_ref()
    }

    pub fn published_at(&self) -> Option<Time> {
        self.inner.published_at
    }

    pub fn updated_at(&self) -> Option<Time> {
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

    pub fn categories(&self) -> &BTreeSet<Category> {
        &self.inner.categories
    }
}

impl<B> EntryInner<B> {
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
