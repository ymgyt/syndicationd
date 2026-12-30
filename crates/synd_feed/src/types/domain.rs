use dom_query::Document;
use synd_domain::feed::{self, Feed, FeedId, FeedUrl, FeedUrlError};

use super::{FeedMeta, FeedType, Generator, Link, LinkTarget, Person, Text};

impl FeedMeta {
    /// Combines a parsed snapshot with the identity assigned by the registry.
    pub fn into_feed(self, id: FeedId) -> Result<Feed, FeedUrlError> {
        Ok(Feed {
            id,
            url: FeedUrl::try_from(self.url.into_inner())?,
            feed_type: self.feed_type.into(),
            title: self
                .title
                .and_then(Text::into_plain_text)
                .and_then(|text| text.parse().ok()),
            updated_at: self.updated,
            published_at: self.published,
            authors: self.authors.into_iter().map(Into::into).collect(),
            description: self.description.and_then(Text::into_plain_text),
            links: self.links.into_iter().map(Into::into).collect(),
            generator: self.generator.map(Into::into),
        })
    }
}

impl Text {
    fn into_plain_text(self) -> Option<String> {
        let media_type = self
            .content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        let text = if ["text/html", "application/xhtml", "application/xhtml+xml"]
            .iter()
            .any(|html| media_type.eq_ignore_ascii_case(html))
        {
            let document = Document::fragment(self.content.as_str());
            document.select("head, script, style, template").remove();
            document.formatted_text().to_string()
        } else {
            self.content
        };
        (!text.trim().is_empty()).then_some(text)
    }
}

impl From<FeedType> for feed::FeedType {
    fn from(value: FeedType) -> Self {
        match value {
            FeedType::Atom => Self::Atom,
            FeedType::JSON => Self::Json,
            FeedType::RSS0 => Self::Rss0,
            FeedType::RSS1 => Self::Rss1,
            FeedType::RSS2 => Self::Rss2,
        }
    }
}

impl From<Person> for feed::Person {
    fn from(value: Person) -> Self {
        Self {
            name: value.name,
            uri: value.uri,
            email: value.email,
        }
    }
}

impl From<Link> for feed::Link {
    fn from(value: Link) -> Self {
        Self {
            href: value.href,
            target: value.target.map(|target| match target {
                LinkTarget::Comments => feed::LinkTarget::Comments,
                LinkTarget::CommentsFeed => feed::LinkTarget::CommentsFeed,
            }),
            rel: value.rel,
            media_type: value.media_type,
            href_lang: value.href_lang,
            title: value.title,
            length: value.length,
        }
    }
}

impl From<Generator> for feed::Generator {
    fn from(value: Generator) -> Self {
        Self {
            content: value.content,
            uri: value.uri,
            version: value.version,
        }
    }
}
