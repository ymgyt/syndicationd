use bon::Builder;
use serde::{Deserialize, Serialize};

use crate::types::Link;

/// Content declared inline by an entry or referenced as an external resource.
#[allow(
    clippy::struct_field_names,
    reason = "content_type is the feed domain term shared with Text"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Builder)]
#[serde(rename_all = "snake_case")]
pub struct Content {
    body: Option<String>,
    content_type: String,
    length: Option<u64>,
    src: Option<Link>,
}

impl Content {
    /// Returns the inline content body when one was declared.
    pub fn body(&self) -> Option<&str> {
        self.body.as_deref()
    }

    /// Returns the declared media type, such as `text/plain` or `text/html`.
    pub fn content_type(&self) -> &str {
        &self.content_type
    }

    /// Returns the declared content length in bytes.
    pub fn length(&self) -> Option<u64> {
        self.length
    }

    /// Returns the external content resource when one was declared.
    pub fn src(&self) -> Option<&Link> {
        self.src.as_ref()
    }
}
