use std::{collections::BTreeMap, fmt};

use bon::Builder;
use feed_rs::model as feedrs;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use synd_domain::feed::FeedUrl;

use crate::types::{FeedType, Link, Person, Text, Time};

use super::{Content, EntryId, EntryIdError};

pub use feed_rs::model::Entry as SourceEntry;

/// A category declared by the publisher of an entry.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EntryCategory {
    pub term: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl From<feedrs::Category> for EntryCategory {
    fn from(category: feedrs::Category) -> Self {
        Self {
            term: category.term,
            scheme: category.scheme,
            label: category.label,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Builder)]
#[serde(rename_all = "snake_case")]
pub struct Entry {
    id: EntryId,
    title: Option<Text>,
    updated: Option<Time>,
    #[builder(default)]
    authors: Vec<Person>,
    #[serde(default, deserialize_with = "deserialize_categories")]
    #[builder(default, with = |categories: Vec<EntryCategory>| normalize_categories(categories))]
    categories: Vec<EntryCategory>,
    content: Option<Content>,
    #[builder(default)]
    links: Vec<Link>,
    summary: Option<Text>,
    published: Option<Time>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[builder(default)]
    labels: BTreeMap<String, Value>,
}

// Entry equality determines whether a new observation produces an update.
fn normalize_categories(mut categories: Vec<EntryCategory>) -> Vec<EntryCategory> {
    categories.retain(|category| !category.term.is_empty());
    categories.sort_unstable();
    categories.dedup();
    categories
}

fn deserialize_categories<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<EntryCategory>, D::Error> {
    Vec::deserialize(deserializer).map(normalize_categories)
}

impl Entry {
    pub fn id(&self) -> &EntryId {
        &self.id
    }

    pub fn title(&self) -> Option<&Text> {
        self.title.as_ref()
    }

    pub fn updated(&self) -> Option<Time> {
        self.updated
    }

    pub fn authors(&self) -> &[Person] {
        &self.authors
    }

    pub fn content(&self) -> Option<&Content> {
        self.content.as_ref()
    }

    pub fn links(&self) -> &[Link] {
        &self.links
    }

    pub fn links_mut(&mut self) -> &mut [Link] {
        &mut self.links
    }

    pub fn published(&self) -> Option<Time> {
        self.published
    }

    pub fn summary(&self) -> Option<&Text> {
        self.summary.as_ref()
    }

    pub fn labels(&self) -> &BTreeMap<String, Value> {
        &self.labels
    }

    pub fn categories(&self) -> &[EntryCategory] {
        &self.categories
    }

    /// Stores categories in a stable order for entry comparison and persistence.
    pub fn set_categories(&mut self, categories: impl IntoIterator<Item = EntryCategory>) {
        self.categories = normalize_categories(categories.into_iter().collect());
    }

    /// Prefer an alternate link, then an untyped article link from RSS or JSON Feed.
    pub fn website_url(&self) -> Option<&str> {
        let mut fallback = None;
        for link in &self.links {
            if link.is_comment_link() {
                continue;
            }
            match link.rel() {
                Some("alternate") => return Some(link.href()),
                None if link.media_type().is_none() && fallback.is_none() => {
                    fallback = Some(link.href());
                }
                _ => {}
            }
        }
        fallback
    }
}

/// An entry with its stable identity resolved from the original source fields.
pub struct IdentifiedEntry {
    id: EntryId,
    format: FeedType,
    source: SourceEntry,
}

impl IdentifiedEntry {
    pub fn identify(
        url: &FeedUrl,
        format: FeedType,
        source: SourceEntry,
    ) -> Result<Self, EntryIdError> {
        let id = EntryId::from_feed_entry(url, format, &source)?;
        Ok(Self { id, format, source })
    }

    pub fn into_entry(self) -> Entry {
        let feedrs::Entry {
            title,
            updated,
            authors,
            content,
            links,
            summary,
            published,
            categories,
            ..
        } = self.source;
        let mut entry = Entry {
            id: self.id,
            title: title.map(Into::into),
            updated: updated.map(|time| time.timestamp()),
            authors: authors.into_iter().map(Into::into).collect(),
            content: content.map(Into::into),
            links: links.into_iter().map(Into::into).collect(),
            summary: summary.map(Into::into),
            published: published.map(|time| time.timestamp()),
            categories: Vec::new(),
            labels: BTreeMap::new(),
        };
        if self.format != FeedType::JSON {
            entry.set_categories(categories.into_iter().map(EntryCategory::from));
        }
        entry
    }
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("updated", &self.updated())
            .field("published", &self.published())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;

    #[test]
    fn converts_owned_fields_from_feed_rs_entry() {
        let updated: Time = "2026-07-19T12:00:00Z".parse().unwrap();
        let published: Time = "2026-07-18T12:00:00Z".parse().unwrap();
        let source = feedrs::Entry {
            id: "source-entry-id".into(),
            title: Some(feedrs::Text {
                content: "Entry title".into(),
                content_type: "text/plain".parse().unwrap(),
                src: None,
            }),
            updated: Some(updated.to_zoned_datetime(TimeZone::UTC)),
            authors: vec![feedrs::Person {
                name: Some("Author".into()),
                uri: Some("https://example.com/author".into()),
                email: Some("author@example.com".into()),
                role: None,
            }],
            content: Some(feedrs::Content {
                body: Some("Entry body".into()),
                content_type: "text/plain".parse().unwrap(),
                length: Some(10),
                src: None,
            }),
            links: vec![feedrs::Link {
                href: "https://example.com/entry".into(),
                target: None,
                rel: Some("alternate".into()),
                media_type: Some("text/html".into()),
                href_lang: None,
                title: None,
                length: None,
            }],
            summary: Some(feedrs::Text {
                content: "Entry summary".into(),
                content_type: "text/plain".parse().unwrap(),
                src: None,
            }),
            published: Some(published.to_zoned_datetime(TimeZone::UTC)),
            ..Default::default()
        };

        let entry = IdentifiedEntry::identify(
            &FeedUrl::parse("https://example.com/feed.xml").unwrap(),
            FeedType::Atom,
            source,
        )
        .unwrap()
        .into_entry();

        assert_eq!(entry.title().map(Text::content), Some("Entry title"));
        assert_eq!(entry.updated(), Some(updated));
        assert_eq!(entry.authors()[0].name(), Some("Author"));
        assert_eq!(entry.content().and_then(Content::body), Some("Entry body"));
        assert_eq!(entry.links()[0].href(), "https://example.com/entry");
        assert_eq!(entry.summary().map(Text::content), Some("Entry summary"));
        assert_eq!(entry.published(), Some(published));
    }

    #[test]
    fn category_order_and_duplicates_do_not_change_entry_equality() {
        let categories = ["rust", "", "linux", "rust"].map(|term| EntryCategory {
            term: term.into(),
            scheme: None,
            label: None,
        });
        let id = EntryId::parse(format!("synd:entry:v1:{}", "a".repeat(64))).unwrap();
        let mut observed = Entry::builder().id(id.clone()).build();
        observed.set_categories([categories[2].clone(), categories[0].clone()]);
        let built = Entry::builder()
            .id(id)
            .categories(categories.to_vec())
            .build();
        let mut stored = serde_json::to_value(&built).unwrap();
        stored["categories"] = serde_json::json!(categories);
        assert_eq!(built, observed);
        assert_eq!(serde_json::from_value::<Entry>(stored).unwrap(), observed);
    }

    #[test]
    fn atom_entry_categories_keep_their_terms_schemes_and_labels() {
        let url = FeedUrl::parse("https://example.com/feed").unwrap();
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom">
            <title>Research</title><category term="feed only"/>
            <entry><id>urn:example:1</id><title>Paper</title>
                <category term="AI, ML" scheme="https://example.com/topics" label="Research"/>
            </entry></feed>"#;
        let feed = crate::feed::service::FeedService::parse_feed(url, xml.as_bytes()).unwrap();
        let entry = feed.entries().next().unwrap();
        let stored = serde_json::to_value(entry).unwrap();
        assert_eq!(
            stored["categories"],
            serde_json::json!([{ "term": "AI, ML", "scheme": "https://example.com/topics", "label": "Research" }])
        );
        assert!(entry.labels().is_empty());
        assert_eq!(
            serde_json::from_value::<Entry>(stored)
                .unwrap()
                .categories(),
            entry.categories()
        );
    }
}
