use crate::event::SubscriptionChangedEvent;

use super::{FeedSubscriptionAttrs, Subscription};

/// Result of applying the requested terms to an existing subscription.
pub(super) enum SubscriptionUpdate {
    Unchanged,
    Changed(SubscriptionChangedEvent),
}

impl Subscription {
    pub(super) fn update(&mut self, attrs: FeedSubscriptionAttrs) -> SubscriptionUpdate {
        if self.labels == attrs.labels && self.crawl_policy == attrs.crawl_policy {
            return SubscriptionUpdate::Unchanged;
        }
        self.labels = attrs.labels;
        self.crawl_policy = attrs.crawl_policy;
        SubscriptionUpdate::Changed(SubscriptionChangedEvent::new(self.key(), self.attrs()))
    }
}
