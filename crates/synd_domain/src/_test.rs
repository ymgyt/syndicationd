//! Constructors for domain values used in tests.

use std::collections::BTreeSet;

use uuid::Uuid;

use crate::feed::{
    Feed, FeedId, FeedInner, FeedType, FeedUrl, Link,
    entry::{Body, EntryInner},
};

/// Returns an entry with all optional fields absent and all collections empty.
pub fn empty_entry() -> EntryInner {
    EntryInner {
        original_id: None,
        title: None,
        published_at: None,
        updated_at: None,
        authors: vec![],
        links: vec![],
        body: Body::default(),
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

/// Returns an Atom feed with a stable ID, URL and title for each seed.
pub fn feed(seed: u64) -> Feed {
    let id = FeedId::from(Uuid::from_u128(u128::from(seed)));
    let inner = FeedInner {
        url: FeedUrl::parse(&format!("https://example.org/feed/{seed}")).unwrap(),
        feed_type: FeedType::Atom,
        title: Some(format!("Feed {seed}").parse().unwrap()),
        updated_at: None,
        published_at: None,
        authors: vec![],
        description: None,
        links: vec![],
        generator: None,
    };
    Feed::new(id, inner)
}
