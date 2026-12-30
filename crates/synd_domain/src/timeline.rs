use std::fmt;

use serde::{Deserialize, Serialize};

use crate::macros::define_uuid_id;

/// A named timeline and its membership rule at the time of the read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    pub id: TimelineId,
    pub name: TimelineName,
    pub filter_expression: CelText,
    /// Latest committed change to the entries on this timeline.
    pub last_seq: i64,
}

define_uuid_id! {
    /// Stable identity of a timeline, independent of its name.
    pub struct TimelineId;
    generate = new_v4;
}

/// Name given to a timeline by the subscriber.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "String")]
pub struct TimelineName(String);

impl TimelineName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for TimelineName {
    fn from(name: String) -> Self {
        Self(name)
    }
}

impl From<&str> for TimelineName {
    fn from(name: &str) -> Self {
        Self::from(name.to_owned())
    }
}

impl fmt::Display for TimelineName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The original CEL source text of a timeline filter expression.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CelText(String);

impl CelText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for CelText {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl From<String> for CelText {
    fn from(text: String) -> Self {
        Self(text)
    }
}
