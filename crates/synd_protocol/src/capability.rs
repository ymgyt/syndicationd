use std::fmt;

use serde::{Deserialize, Serialize};

/// A named timeline exposes the same GraphQL fields in lists and ID lookups.
pub const NAMED_TIMELINES: &str = "timeline.named.v5";
/// Subscriptions accept a JSON object of labels.
pub const SUBSCRIPTION_WRITE: &str = "subscription.write.v2";
pub const FEED_REFRESH: &str = "feed.refresh";

pub fn local_api_capabilities() -> CapabilitySet {
    CapabilitySet::new([NAMED_TIMELINES, SUBSCRIPTION_WRITE, FEED_REFRESH])
}

/// Capability names negotiated across the client/server protocol.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilitySet {
    names: Vec<String>,
}

impl CapabilitySet {
    pub fn new(names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            names: names.into_iter().map(Into::into).collect(),
        }
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    #[must_use]
    pub fn missing_from(&self, available: &Self) -> Self {
        Self::new(
            self.names
                .iter()
                .filter(|name| !available.names.contains(name))
                .cloned(),
        )
    }
}

impl fmt::Display for CapabilitySet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.names.is_empty() {
            return f.write_str("<none>");
        }

        f.write_str(&self.names.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiates_named_timeline_revisions() {
        let legacy = CapabilitySet::new(["timeline.named.v4", SUBSCRIPTION_WRITE, FEED_REFRESH]);
        let current = local_api_capabilities();
        assert_eq!(current.missing_from(&legacy).names(), [NAMED_TIMELINES]);
        assert_eq!(legacy.missing_from(&current).names(), ["timeline.named.v4"]);
    }
}
