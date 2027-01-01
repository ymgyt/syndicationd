//! Constructors for domain values used in tests.

use std::collections::BTreeSet;

use crate::feed::{Link, entry::EntryInner};

/// Returns an entry with all optional fields absent and all collections empty.
pub fn empty_entry() -> EntryInner {
    EntryInner {
        original_id: None,
        title: None,
        published_at: None,
        updated_at: None,
        authors: vec![],
        links: vec![],
        summary: None,
        content: None,
        categories: BTreeSet::new(),
    }
}

/// Returns a link with the given href and the `alternate` relation.
pub fn alternate_link(href: &str) -> Link {
    Link {
        href: href.to_owned(),
        rel: Some("alternate".into()),
        target: None,
        media_type: None,
        href_lang: None,
        title: None,
        length: None,
    }
}
