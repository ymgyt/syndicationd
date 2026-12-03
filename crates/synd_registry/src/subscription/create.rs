use chrono::{DateTime, Utc};

use super::Subscription;
use crate::{SubscribeFeedCommand, crawl::policy::CrawlPolicy, event::FeedSubscribedEvent};

impl Subscription {
    pub(super) fn create(
        command: SubscribeFeedCommand,
        default_crawl_policy: CrawlPolicy,
        subscribed_at: DateTime<Utc>,
    ) -> (Self, FeedSubscribedEvent) {
        let subscription = Self {
            subscriber_id: command.subscriber_id,
            feed_url: command.feed_url,
            labels: command.labels,
            crawl_policy: command.crawl_policy.unwrap_or(default_crawl_policy),
            subscribed_at,
        };
        let event = FeedSubscribedEvent::new(subscription.key(), subscription.attrs());
        (subscription, event)
    }
}
