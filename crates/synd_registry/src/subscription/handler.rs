use std::sync::Arc;

use domain::{
    event::Unsubscribed,
    subscription::{CrawlPolicy, Subscription, SubscriptionAttrs},
};
use stdx::time::Clock;

use super::{SubscribeOutcome, SubscriptionReject, SubscriptionRequest};
use crate::{
    FeedRegistryError,
    command::{SubscribeCommand, SubscribeOutput, UnsubscribeCommand, UnsubscribeOutput},
    db::Db,
    feed::FeedResolver,
    handler::{CommandHandler, HandledCommand},
    journal::{InternalEvent, RecordedEvents},
    query::{Connection, SubscriptionsQuery},
};

/// Handles subscription commands and queries, journaling committed changes.
#[derive(Clone)]
pub(crate) struct SubscriptionHandler {
    db: Db,
    resolver: FeedResolver,
    default_crawl_policy: CrawlPolicy,
    clock: Arc<dyn Clock>,
}

impl SubscriptionHandler {
    pub(crate) fn new(
        db: Db,
        resolver: FeedResolver,
        default_crawl_policy: CrawlPolicy,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            db,
            resolver,
            default_crawl_policy,
            clock,
        }
    }

    pub(crate) async fn list_subscriptions(
        &self,
        query: SubscriptionsQuery,
    ) -> Result<Connection<Subscription>, FeedRegistryError> {
        let page = self
            .db
            .with_read_tx(async |tx| {
                let feed_ids = match &query.condition.feed_urls {
                    Some(urls) => Some(self.resolver.resolve_urls_to_ids(tx, urls).await?),
                    None => None,
                };
                tx.list_subscriptions(query.sort, query.pagination, feed_ids)
                    .await
            })
            .await?;
        Ok(page)
    }
}

impl CommandHandler<SubscribeCommand> for SubscriptionHandler {
    type Output = SubscribeOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: SubscribeCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let feed_url = command.feed_url;
        let attrs = SubscriptionAttrs {
            labels: command.labels,
            crawl_policy: command.crawl_policy.unwrap_or(self.default_crawl_policy),
        };
        let (outcome, recorded_events) = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                if let Some(subscription) = tx.find_subscription_by_feed_url(&feed_url).await? {
                    if subscription.attrs != attrs {
                        return Err(SubscriptionReject::Conflict(feed_url.clone()).into());
                    }
                    return Ok((SubscribeOutcome::Unchanged, RecordedEvents::empty()));
                }

                if let Some(request) = tx.pending_subscription_request(&feed_url).await? {
                    if request.attrs != attrs {
                        return Err(SubscriptionReject::Conflict(feed_url.clone()).into());
                    }
                    return Ok((SubscribeOutcome::from(&request), RecordedEvents::empty()));
                }

                let requested_at = self.clock.now();
                let (request, event) =
                    SubscriptionRequest::create(feed_url.clone(), attrs, requested_at);
                tx.insert_subscription_request(&request).await?;
                let recorded = tx.record_event(event).await?;
                Ok((SubscribeOutcome::from(&request), recorded))
            })
            .await?;
        Ok(HandledCommand {
            output: SubscribeOutput { feed_url, outcome },
            recorded_events,
        })
    }
}

impl CommandHandler<UnsubscribeCommand> for SubscriptionHandler {
    type Output = UnsubscribeOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: UnsubscribeCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let subscription_id = command.subscription_id;
        let recorded_events = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                let feed_id = tx.delete_subscription(subscription_id).await?;
                let event = Unsubscribed {
                    subscription_id,
                    feed_id,
                };
                Ok(tx
                    .record_event(InternalEvent::new(self.clock.now(), event))
                    .await?)
            })
            .await?;
        Ok(HandledCommand {
            output: UnsubscribeOutput { subscription_id },
            recorded_events,
        })
    }
}
