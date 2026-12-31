use bon::Builder;
use serde::{Deserialize, Serialize};

pub type Time = jiff::Timestamp;

mod requirement;
pub use requirement::Requirement;

mod category;
pub use category::Category;

mod labels;
pub use labels::{Labels, SubscriptionLabels};

mod feed_type;
pub use feed_type::FeedType;

/// Text content with its media type and optional source URI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Builder)]
#[serde(rename_all = "snake_case")]
pub struct Text {
    content: String,
    content_type: String,
    src: Option<String>,
}

impl Text {
    /// Returns the textual payload.
    pub fn content(&self) -> &str {
        &self.content
    }

    /// Returns the declared media type, such as `text/plain` or `text/html`.
    pub fn content_type(&self) -> &str {
        &self.content_type
    }

    /// Returns the source URI when the text references external content.
    pub fn src(&self) -> Option<&str> {
        self.src.as_deref()
    }
}

/// Person credited by a feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Builder)]
#[serde(rename_all = "snake_case")]
pub struct Person {
    #[serde(default, deserialize_with = "deserialize_person_name")]
    name: Option<String>,
    uri: Option<String>,
    email: Option<String>,
}

impl Person {
    /// Returns the human-readable person name when available.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Returns the associated profile or homepage URI.
    pub fn uri(&self) -> Option<&str> {
        self.uri.as_deref()
    }

    /// Returns the email address when supplied by the feed.
    pub fn email(&self) -> Option<&str> {
        self.email.as_deref()
    }
}

fn deserialize_person_name<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let name = Option::<String>::deserialize(deserializer)?;
    // Older feed snapshots stored missing names as empty strings.
    Ok(name.filter(|name| !name.trim().is_empty()))
}

/// The resource identified by a comment link in a feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkTarget {
    Comments,
    CommentsFeed,
}

/// Link relation declared by a feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Builder)]
#[serde(rename_all = "snake_case")]
pub struct Link {
    href: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<LinkTarget>,
    rel: Option<String>,
    media_type: Option<String>,
    href_lang: Option<String>,
    title: Option<String>,
    length: Option<u64>,
}

impl Link {
    /// Returns the target URI.
    pub fn href(&self) -> &str {
        &self.href
    }

    /// Returns the target URI for editing.
    pub fn href_mut(&mut self) -> &mut String {
        &mut self.href
    }

    pub(crate) fn is_comment_link(&self) -> bool {
        matches!(
            self.target,
            Some(LinkTarget::Comments | LinkTarget::CommentsFeed)
        )
    }

    /// Returns the link relation, such as `self` or `alternate`.
    pub fn rel(&self) -> Option<&str> {
        self.rel.as_deref()
    }

    /// Returns the media type of the target resource.
    pub fn media_type(&self) -> Option<&str> {
        self.media_type.as_deref()
    }

    /// Returns the language tag for the target resource.
    pub fn href_lang(&self) -> Option<&str> {
        self.href_lang.as_deref()
    }

    /// Returns the human-readable link title.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Returns the target resource length in bytes.
    pub fn length(&self) -> Option<u64> {
        self.length
    }
}
