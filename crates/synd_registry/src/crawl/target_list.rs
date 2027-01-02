use std::sync::Arc;

use domain::{
    FeedId,
    event::{Subscribed, Unsubscribed},
    feed::FeedUrl,
    subscription::CrawlPolicy,
};
use stdx::time::{Clock, SystemClock};
use tracing::{debug, info};

use crate::{
    journal::{
        CrawlTargetActivatedEvent, CrawlTargetDeactivatedEvent, CrawlTargetPolicyChangedEvent,
        EventInput, EventType, InternalEvent, InternalEventKind, Processor, ProcessorError,
        ProcessorId, ProcessorResult, Projector, RegistryEvent, SubscriptionChangedEvent,
    },
    sqlite::Transaction,
};

/// A feed's subscription-derived crawl policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlTarget {
    pub feed_url: FeedUrl,
    pub state: CrawlTargetState,
}

impl CrawlTarget {
    pub fn new(feed_url: FeedUrl, state: CrawlTargetState) -> Self {
        Self { feed_url, state }
    }

    pub fn inactive(feed_url: FeedUrl) -> Self {
        Self::new(feed_url, CrawlTargetState::Inactive)
    }

    fn from_policy(feed_url: FeedUrl, policy: Option<CrawlPolicy>) -> Self {
        match policy {
            Some(effective_policy) => {
                Self::new(feed_url, CrawlTargetState::Active { effective_policy })
            }
            None => Self::inactive(feed_url),
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self.state, CrawlTargetState::Active { .. })
    }

    /// The lifecycle event represented by the transition from `previous` to
    /// this target, if any.
    pub fn lifecycle_event(
        &self,
        previous: Option<&CrawlTargetState>,
    ) -> Option<InternalEventKind> {
        match (previous, &self.state) {
            (
                None | Some(CrawlTargetState::Inactive),
                CrawlTargetState::Active { effective_policy },
            ) => Some(
                CrawlTargetActivatedEvent::new(self.feed_url.clone(), *effective_policy).into(),
            ),
            (
                Some(CrawlTargetState::Active {
                    effective_policy: previous_policy,
                }),
                CrawlTargetState::Active { effective_policy },
            ) if previous_policy != effective_policy => Some(
                CrawlTargetPolicyChangedEvent::new(self.feed_url.clone(), *effective_policy).into(),
            ),
            (Some(CrawlTargetState::Active { .. }), CrawlTargetState::Inactive) => {
                Some(CrawlTargetDeactivatedEvent::new(self.feed_url.clone()).into())
            }
            _ => None,
        }
    }

    fn log_lifecycle_event(event: &InternalEventKind) {
        match event {
            InternalEventKind::CrawlTargetActivated(event) => {
                info!(
                    feed_url = event.feed_url.as_str(),
                    policy = ?event.policy.polling,
                    "crawl target activated"
                );
            }
            InternalEventKind::CrawlTargetPolicyChanged(event) => {
                info!(
                    feed_url = event.feed_url.as_str(),
                    policy = ?event.policy.polling,
                    "crawl target policy changed"
                );
            }
            InternalEventKind::CrawlTargetDeactivated(event) => {
                info!(
                    feed_url = event.feed_url.as_str(),
                    "crawl target deactivated"
                );
            }
            _ => {}
        }
    }
}

/// Whether a feed should be crawled, and under which effective policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrawlTargetState {
    Active { effective_policy: CrawlPolicy },
    Inactive,
}

/// Event input used to project crawl target state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlTargetProjInput {
    feed_id: FeedId,
}

impl EventInput for CrawlTargetProjInput {
    const INTERESTS: &'static [EventType] = &[
        Subscribed::TYPE,
        SubscriptionChangedEvent::TYPE,
        Unsubscribed::TYPE,
    ];

    fn from_event(event: InternalEvent) -> ProcessorResult<Self> {
        let feed_id = match event.kind {
            InternalEventKind::Subscribed(event) => event.feed_id,
            InternalEventKind::SubscriptionChanged(event) => event.feed_id,
            InternalEventKind::Unsubscribed(event) => event.feed_id,
            other => {
                return Err(ProcessorError::unexpected_input(
                    "crawl target projection event",
                    &other,
                ));
            }
        };
        Ok(Self { feed_id })
    }
}

/// Projects subscription lifecycle events into the crawl target list.
#[derive(Clone)]
pub struct CrawlTargetProj {
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for CrawlTargetProj {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrawlTargetProj").finish_non_exhaustive()
    }
}

impl CrawlTargetProj {
    pub fn new() -> Self {
        Self::with_clock(Arc::new(SystemClock))
    }

    pub(crate) fn with_clock(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}

impl Default for CrawlTargetProj {
    fn default() -> Self {
        Self::new()
    }
}

impl Processor for CrawlTargetProj {
    type Input = CrawlTargetProjInput;

    fn id(&self) -> ProcessorId {
        ProcessorId::CrawlTargetProjection
    }
}

impl Projector for CrawlTargetProj {
    async fn project(
        &mut self,
        tx: &mut Transaction<'_>,
        input: CrawlTargetProjInput,
    ) -> ProcessorResult<Vec<InternalEvent>> {
        let (feed_url, previous, policy) = tx.crawl_target_inputs(input.feed_id).await?;
        let target = CrawlTarget::from_policy(feed_url, policy);
        tx.save_crawl_target_state(input.feed_id, &target.state)
            .await?;

        debug!(
            feed_url = target.feed_url.as_str(),
            ?target.state,
            "crawl target projected"
        );
        let event = target.lifecycle_event(previous.as_ref());
        if let Some(event) = &event {
            CrawlTarget::log_lifecycle_event(event);
        }
        Ok(event
            .into_iter()
            .map(|kind| InternalEvent::new(self.clock.now(), kind))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use domain::{
        feed::FeedUrl,
        subscription::{CrawlPolicy, PollingPolicy},
    };

    use super::{CrawlTarget, CrawlTargetState};

    fn feed_url() -> FeedUrl {
        FeedUrl::parse("https://example.com/feed.xml").unwrap()
    }

    #[test]
    fn crawl_target_uses_the_subscription_interval() {
        let policy = CrawlPolicy {
            polling: PollingPolicy::Every(Duration::from_mins(10)),
        };
        let target = CrawlTarget::from_policy(feed_url(), Some(policy));
        assert_eq!(
            target.state,
            CrawlTargetState::Active {
                effective_policy: policy
            }
        );
    }

    #[test]
    fn never_polling_keeps_the_target_active_for_manual_requests() {
        let policy = CrawlPolicy {
            polling: PollingPolicy::Never,
        };
        let target = CrawlTarget::from_policy(feed_url(), Some(policy));

        assert_eq!(
            target.state,
            CrawlTargetState::Active {
                effective_policy: policy,
            }
        );
    }

    #[test]
    fn crawl_target_decision_is_inactive_without_subscriptions() {
        let target = CrawlTarget::from_policy(feed_url(), None);

        assert_eq!(target.state, CrawlTargetState::Inactive);
    }
}
