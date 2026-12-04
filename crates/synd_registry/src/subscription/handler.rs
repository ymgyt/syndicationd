use std::sync::Arc;

use synd_support::time::Clock;

use super::{
    SubReject, SubscribeOutcome, Subscription, SubscriptionKey, UnsubscribeOutcome,
    update::SubscriptionUpdate,
};
use crate::{
    FeedRegistryError,
    command::{
        SubscribeFeedCommand, SubscribeFeedOutput, UnsubscribeFeedCommand, UnsubscribeFeedOutput,
    },
    crawl::policy::CrawlPolicy,
    event::RecordedEvents,
    handler::{CommandHandler, HandledCommand},
    sqlite::db2,
};

/// Handles subscription commands and journals committed changes.
#[derive(Clone)]
pub(crate) struct SubHandler {
    db: db2::Db,
    default_crawl_policy: CrawlPolicy,
    clock: Arc<dyn Clock>,
}

impl SubHandler {
    pub(crate) fn new(
        db: db2::Db,
        default_crawl_policy: CrawlPolicy,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            db,
            default_crawl_policy,
            clock,
        }
    }
}

impl CommandHandler<SubscribeFeedCommand> for SubHandler {
    type Output = SubscribeFeedOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: SubscribeFeedCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let key = SubscriptionKey::new(command.subscriber_id.clone(), command.feed_url.clone());
        let (outcome, recorded_events) = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                let current = tx.find_subscription(&key).await?;
                let now = self.clock.now();
                match current {
                    None => {
                        let (subscription, event) =
                            Subscription::create(command, self.default_crawl_policy, now);
                        tx.insert_subscription(&subscription).await?;
                        let recorded = tx.record_event(event, now).await?;
                        Ok((SubscribeOutcome::Subscribed(key), recorded))
                    }
                    Some(mut subscription) => {
                        match subscription.update(command, self.default_crawl_policy) {
                            SubscriptionUpdate::Unchanged => {
                                Ok((SubscribeOutcome::Unchanged(key), RecordedEvents::empty()))
                            }
                            SubscriptionUpdate::Changed(event) => {
                                tx.save_subscription(&subscription).await?;
                                let recorded = tx.record_event(event, now).await?;
                                Ok((SubscribeOutcome::Changed(key), recorded))
                            }
                        }
                    }
                }
            })
            .await?;
        Ok(HandledCommand {
            output: SubscribeFeedOutput { outcome },
            recorded_events,
        })
    }
}

impl CommandHandler<UnsubscribeFeedCommand> for SubHandler {
    type Output = UnsubscribeFeedOutput;
    type Error = FeedRegistryError;

    async fn handle(
        &self,
        command: UnsubscribeFeedCommand,
    ) -> Result<HandledCommand<Self::Output>, Self::Error> {
        let key = SubscriptionKey::new(command.subscriber_id, command.feed_url);
        let recorded_events = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                let subscription = tx
                    .find_subscription(&key)
                    .await?
                    .ok_or_else(|| SubReject::NotSubscribed(key.clone()))?;
                let event = subscription.unsubscribe();
                tx.delete_subscription(&key).await?;
                Ok(tx.record_event(event, self.clock.now()).await?)
            })
            .await?;
        Ok(HandledCommand {
            output: UnsubscribeFeedOutput {
                outcome: UnsubscribeOutcome::Unsubscribed(key),
            },
            recorded_events,
        })
    }
}
