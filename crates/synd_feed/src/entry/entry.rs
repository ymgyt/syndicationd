use std::{collections::BTreeMap, fmt};

use bon::Builder;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::types::{Link, Person, Text, Time};

use super::{Content, EntryId};

/// A category declared by the publisher of an entry.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EntryCategory {
    pub term: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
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

    use super::*;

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
}
