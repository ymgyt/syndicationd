use std::sync::Arc;

use chrono::SubsecRound as _;
use synd_support::time::Clock;

use super::{
    FeedSubscriptionAttrs, SubReject, SubscribeOutcome, SubscriptionKey, SubscriptionRequest,
    UnsubscribeOutcome, request::SubscriptionRequestUpdate, update::SubscriptionUpdate,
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
        let key = SubscriptionKey::new(command.subscriber_id, command.feed_url);
        let attrs = FeedSubscriptionAttrs {
            labels: command.labels,
            crawl_policy: command.crawl_policy.unwrap_or(self.default_crawl_policy),
        };
        let (outcome, recorded_events) = self
            .db
            .with_write_tx(async |tx| -> Result<_, FeedRegistryError> {
                let current = tx.find_subscription(&key).await?;
                match current {
                    None => {
                        if let Some(mut request) = tx.pending_subscription_request(&key).await? {
                            if let SubscriptionRequestUpdate::Changed = request.update(attrs) {
                                tx.update_subscription_request(&request).await?;
                            }
                            return Ok((
                                SubscribeOutcome::Requested {
                                    requested_at: request.requested_at,
                                },
                                RecordedEvents::empty(),
                            ));
                        }
                        // Match subscription_request.requested_at on subsequent submissions.
                        let requested_at = self.clock.now().trunc_subsecs(6);
                        let (request, event) =
                            SubscriptionRequest::create(key.clone(), attrs, requested_at);
                        tx.insert_subscription_request(&request).await?;
                        let recorded = tx.record_event(event, requested_at).await?;
                        Ok((SubscribeOutcome::Requested { requested_at }, recorded))
                    }
                    Some(mut subscription) => match subscription.update(attrs) {
                        SubscriptionUpdate::Unchanged => {
                            Ok((SubscribeOutcome::Unchanged, RecordedEvents::empty()))
                        }
                        SubscriptionUpdate::Changed(event) => {
                            tx.save_subscription(&subscription).await?;
                            let recorded = tx.record_event(event, self.clock.now()).await?;
                            Ok((SubscribeOutcome::Changed, recorded))
                        }
                    },
                }
            })
            .await?;
        Ok(HandledCommand {
            output: SubscribeFeedOutput {
                subscription: key,
                outcome,
            },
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
