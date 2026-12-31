use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    entity::{FieldPatch, Update},
    macros::define_uuid_id,
};

mod filter;

pub use filter::{CelSrc, Filter};

/// A named timeline and its membership rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    id: TimelineId,
    attrs: TimelineAttrs,
    last_seq: i64,
}

/// Editable attributes of a timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineAttrs {
    pub name: TimelineName,
    pub filter: Filter,
}

/// Requested changes to a timeline's attributes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimelinePatch {
    pub name: FieldPatch<TimelineName>,
    pub filter: FieldPatch<Filter>,
}

/// Whether a change to the definition affected the membership rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelineChange {
    pub filter_changed: bool,
}

impl Timeline {
    pub fn new(attrs: TimelineAttrs) -> Self {
        Self {
            id: TimelineId::generate(),
            attrs,
            last_seq: 0,
        }
    }

    pub fn restore(id: TimelineId, attrs: TimelineAttrs, last_seq: i64) -> Self {
        Self {
            id,
            attrs,
            last_seq,
        }
    }

    pub fn id(&self) -> TimelineId {
        self.id
    }

    pub fn attrs(&self) -> &TimelineAttrs {
        &self.attrs
    }

    /// Latest committed change to the entries on this timeline.
    pub fn last_seq(&self) -> i64 {
        self.last_seq
    }

    pub fn update(&mut self, patch: TimelinePatch) -> Update<TimelineChange> {
        let name_changed = patch.name.apply_to(&mut self.attrs.name);
        let filter_changed = patch.filter.apply_to(&mut self.attrs.filter);
        if name_changed || filter_changed {
            Update::Changed(TimelineChange { filter_changed })
        } else {
            Update::Unchanged
        }
    }
}

define_uuid_id! {
    /// Stable identity of a timeline, independent of its name.
    pub struct TimelineId;
    generate = new_v4;
}

/// Name given to a timeline by the subscriber.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_distinguishes_renames_from_filter_changes() {
        let id = TimelineId::generate();
        let mut timeline = Timeline::restore(
            id,
            TimelineAttrs {
                name: "All".into(),
                filter: Filter::match_all(),
            },
            42,
        );
        let rename = TimelinePatch {
            name: FieldPatch::Set("News".into()),
            filter: FieldPatch::Set(Filter::match_all()),
        };
        assert_eq!(
            timeline.update(rename.clone()),
            Update::Changed(TimelineChange {
                filter_changed: false
            })
        );
        assert_eq!(timeline.attrs().name.as_str(), "News");
        assert_eq!(timeline.update(rename), Update::Unchanged);

        let filter = Filter::new_unchecked("false".into());
        let change = timeline.update(TimelinePatch {
            filter: FieldPatch::Set(filter.clone()),
            ..TimelinePatch::default()
        });
        assert_eq!(
            change,
            Update::Changed(TimelineChange {
                filter_changed: true
            })
        );
        assert_eq!(timeline.attrs().name.as_str(), "News");
        assert_eq!(timeline.attrs().filter, filter);
        assert_eq!(timeline.id(), id);
        assert_eq!(timeline.last_seq(), 42);
    }
}
