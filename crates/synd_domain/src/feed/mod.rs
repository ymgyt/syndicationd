use std::path::Path;

use ::url::Url;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{entity::Update, macros::define_uuid_id};

pub mod entry;
mod generator;
mod link;
mod person;
mod title;
mod url;

pub use generator::Generator;
pub use link::{Link, LinkTarget};
pub use person::Person;
pub use title::{EmptyTitle, Title};
pub use url::{FeedUrl, FeedUrlError};

define_uuid_id! {
    /// Stable identity of a registered feed across subscriptions.
    #[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
    pub struct FeedId;
}

/// A registered feed with its latest successfully parsed fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Feed {
    id: FeedId,
    #[serde(flatten)]
    inner: FeedInner,
}

/// Feed fields available from a single observation before registration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct FeedInner {
    pub url: FeedUrl,
    pub feed_type: FeedType,
    pub title: Option<Title>,
    #[cfg_attr(feature = "jsonschema", schemars(with = "Option<String>", extend("format" = "date-time")))]
    pub updated_at: Option<Timestamp>,
    #[cfg_attr(feature = "jsonschema", schemars(with = "Option<String>", extend("format" = "date-time")))]
    pub published_at: Option<Timestamp>,
    pub authors: Vec<Person>,
    /// Plain text with line breaks preserved.
    pub description: Option<String>,
    pub links: Vec<Link>,
    pub generator: Option<Generator>,
}

impl Feed {
    pub fn new(id: FeedId, inner: FeedInner) -> Self {
        Self { id, inner }
    }

    pub fn into_parts(self) -> (FeedId, FeedInner) {
        (self.id, self.inner)
    }

    /// Applies a later observation of the same feed while preserving its identity.
    pub fn update(&mut self, inner: FeedInner) -> Update<()> {
        if self.inner == inner {
            return Update::Unchanged;
        }
        self.inner = inner;
        Update::Changed(())
    }

    pub fn id(&self) -> FeedId {
        self.id
    }

    pub fn url(&self) -> &FeedUrl {
        &self.inner.url
    }

    pub fn feed_type(&self) -> FeedType {
        self.inner.feed_type
    }

    pub fn title(&self) -> Option<&Title> {
        self.inner.title.as_ref()
    }

    pub fn updated_at(&self) -> Option<Timestamp> {
        self.inner.updated_at
    }

    pub fn published_at(&self) -> Option<Timestamp> {
        self.inner.published_at
    }

    pub fn authors(&self) -> &[Person] {
        &self.inner.authors
    }

    pub fn description(&self) -> Option<&str> {
        self.inner.description.as_deref()
    }

    pub fn links(&self) -> &[Link] {
        &self.inner.links
    }

    pub fn generator(&self) -> Option<&Generator> {
        self.inner.generator.as_ref()
    }

    /// Falls back to publication time when the feed omits its update time.
    pub fn last_modified_at(&self) -> Option<Timestamp> {
        self.updated_at().or(self.published_at())
    }

    /// Returns the first HTTP or HTTPS website URL matching the feed format.
    pub fn website_url(&self) -> Option<Url> {
        self.links().iter().find_map(|link| {
            let url = Url::parse(&link.href).ok().filter(url::is_http)?;
            let website = match self.feed_type() {
                FeedType::Atom => link.rel.as_deref() == Some("alternate"),
                FeedType::Json => !Path::new(url.path())
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json")),
                FeedType::Rss0 => false,
                FeedType::Rss1 | FeedType::Rss2 => link.rel.as_deref() != Some("self"),
            };
            website.then_some(url)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub enum FeedType {
    Atom,
    Json,
    Rss0,
    Rss1,
    Rss2,
}

impl FeedType {
    pub fn is_rss(self) -> bool {
        matches!(self, Self::Rss0 | Self::Rss1 | Self::Rss2)
    }
}

#[cfg(test)]
mod tests {
    use super::Update;
    use crate::_test::feed;

    #[test]
    fn update() {
        let mut feed = feed(1);
        let (id, mut inner) = feed.clone().into_parts();
        inner.title = Some("Rust news".parse().unwrap());

        assert_eq!(feed.update(inner.clone()), Update::Changed(()));
        assert_eq!(feed.id(), id);
        assert_eq!(feed.title(), inner.title.as_ref());
        assert_eq!(feed.update(inner), Update::Unchanged);
    }
}
