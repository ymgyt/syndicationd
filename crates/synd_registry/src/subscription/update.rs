use crate::{SubscribeFeedCommand, crawl::policy::CrawlPolicy, event::SubscriptionChangedEvent};

use super::Subscription;

/// Result of applying the requested terms to an existing subscription.
pub(super) enum SubscriptionUpdate {
    Unchanged,
    Changed(SubscriptionChangedEvent),
}

impl Subscription {
    pub(super) fn update(
        &mut self,
        command: SubscribeFeedCommand,
        default_crawl_policy: CrawlPolicy,
    ) -> SubscriptionUpdate {
        let policy = command.crawl_policy.unwrap_or(default_crawl_policy);
        if self.labels == command.labels && self.crawl_policy == policy {
            return SubscriptionUpdate::Unchanged;
        }
        self.labels = command.labels;
        self.crawl_policy = policy;
        SubscriptionUpdate::Changed(SubscriptionChangedEvent::new(self.key(), self.attrs()))
    }
}
