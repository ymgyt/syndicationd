use std::collections::BTreeSet;

use dom_query::Document;
use domain::feed::{
    FeedInner, FeedType, FeedUrl, Generator, Link, LinkTarget, Person, Title,
    entry::{Body, Category, Content, EntryInner},
};

/// Separates feed fields from articles while the feed format is still available.
pub(super) fn split_feed(url: FeedUrl, feed: feed_rs::model::Feed) -> (FeedInner, Vec<EntryInner>) {
    let feed_type = match feed.feed_type {
        feed_rs::model::FeedType::Atom => FeedType::Atom,
        feed_rs::model::FeedType::JSON => FeedType::Json,
        feed_rs::model::FeedType::RSS0 => FeedType::Rss0,
        feed_rs::model::FeedType::RSS1 => FeedType::Rss1,
        feed_rs::model::FeedType::RSS2 => FeedType::Rss2,
    };
    let inner = FeedInner {
        url,
        feed_type,
        title: feed.title.and_then(title),
        updated_at: feed.updated.map(|time| time.timestamp()),
        published_at: feed.published.map(|time| time.timestamp()),
        authors: feed.authors.into_iter().map(person).collect(),
        description: feed.description.and_then(text),
        links: feed.links.into_iter().map(link).collect(),
        generator: feed.generator.map(|generator| Generator {
            content: generator.content,
            uri: generator.uri,
            version: generator.version,
        }),
    };
    let entries = feed
        .entries
        .into_iter()
        .map(|entry| entry_inner(feed_type, entry))
        .collect();
    (inner, entries)
}

fn entry_inner(feed_type: FeedType, entry: feed_rs::model::Entry) -> EntryInner {
    let categories = if feed_type == FeedType::Json {
        BTreeSet::new()
    } else {
        entry
            .categories
            .into_iter()
            .filter_map(|category| {
                Category::new(category.term, category.scheme, category.label).ok()
            })
            .collect()
    };
    EntryInner {
        original_id: entry.id.try_into().ok(),
        title: entry.title.and_then(title),
        published_at: entry.published.map(|time| time.timestamp()),
        updated_at: entry.updated.map(|time| time.timestamp()),
        authors: entry.authors.into_iter().map(person).collect(),
        links: entry.links.into_iter().map(link).collect(),
        body: Body {
            summary: entry.summary.map(summary),
            content: entry.content.map(content),
        },
        categories,
    }
}

fn summary(value: feed_rs::model::Text) -> Content {
    Content {
        content_type: value.content_type.to_string(),
        body: Some(value.content),
        src: value.src.map(|href| Link {
            href,
            target: None,
            rel: None,
            media_type: None,
            href_lang: None,
            title: None,
            length: None,
        }),
    }
}

fn content(value: feed_rs::model::Content) -> Content {
    Content {
        content_type: value.content_type.to_string(),
        body: value.body,
        src: value.src.map(link),
    }
}

fn person(value: feed_rs::model::Person) -> Person {
    Person {
        name: value.name.filter(|name| !name.trim().is_empty()),
        uri: value.uri,
        email: value.email,
    }
}

fn link(value: feed_rs::model::Link) -> Link {
    Link {
        href: value.href,
        target: value.target.map(|target| match target {
            feed_rs::model::LinkTarget::Comments => LinkTarget::Comments,
            feed_rs::model::LinkTarget::CommentsFeed => LinkTarget::CommentsFeed,
        }),
        rel: value.rel,
        media_type: value.media_type,
        href_lang: value.href_lang,
        title: value.title,
        length: value.length,
    }
}

fn title(value: feed_rs::model::Text) -> Option<Title> {
    text(value)?.parse().ok()
}

fn text(value: feed_rs::model::Text) -> Option<String> {
    plain_text(value.content, value.content_type.as_str())
}

fn plain_text(content: String, content_type: &str) -> Option<String> {
    let media_type = content_type.split(';').next().unwrap_or_default().trim();
    let text = if ["text/html", "application/xhtml", "application/xhtml+xml"]
        .iter()
        .any(|html| media_type.eq_ignore_ascii_case(html))
    {
        let document = Document::fragment(content.as_str());
        document.select("head, script, style, template").remove();
        document.formatted_text().to_string()
    } else {
        content
    };
    (!text.trim().is_empty()).then_some(text)
}
