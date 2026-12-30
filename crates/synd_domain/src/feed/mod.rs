use std::path::Path;

use ::url::Url;
use jiff::Timestamp;

use crate::macros::define_uuid_id;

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
    pub struct FeedId;
}

/// A registered feed with its latest successfully parsed fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub id: FeedId,
    pub url: FeedUrl,
    pub feed_type: FeedType,
    pub title: Option<Title>,
    pub updated_at: Option<Timestamp>,
    pub published_at: Option<Timestamp>,
    pub authors: Vec<Person>,
    /// Plain text with line breaks preserved.
    pub description: Option<String>,
    pub links: Vec<Link>,
    pub generator: Option<Generator>,
}

impl Feed {
    /// Falls back to publication time when the feed omits its update time.
    pub fn last_modified_at(&self) -> Option<Timestamp> {
        self.updated_at.or(self.published_at)
    }

    /// Returns the first HTTP or HTTPS website URL matching the feed format.
    pub fn website_url(&self) -> Option<Url> {
        self.links.iter().find_map(|link| {
            let url = Url::parse(&link.href).ok().filter(url::is_http)?;
            let website = match self.feed_type {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedType {
    Atom,
    Json,
    Rss0,
    Rss1,
    Rss2,
}
