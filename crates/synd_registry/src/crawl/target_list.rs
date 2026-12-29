use chrono::{DateTime, Utc};
use synd_feed::types::FeedUrl;
use tracing::{debug, info};

use crate::{
    crawl::policy::{CrawlPolicy, PollingInterval, PollingPolicy},
    event::{
        CrawlTargetActivatedEvent, CrawlTargetDeactivatedEvent, CrawlTargetPolicyChangedEvent,
        Event, EventInput, EventType, FeedSubscribedEvent, FeedUnsubscribedEvent, Processor,
        ProcessorError, ProcessorId, ProcessorResult, Projector, RegistryEvent, SubEvent,
        SubscriptionChangedEvent,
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

    fn from_policies(feed_url: FeedUrl, policies: Vec<CrawlPolicy>) -> Self {
        if policies.is_empty() {
            return Self::inactive(feed_url);
        }

        // Manual applies only when no subscription requests periodic polling.
        let interval = policies
            .into_iter()
            .filter_map(|policy| match policy.polling {
                PollingPolicy::Manual => None,
                PollingPolicy::Interval { interval } => Some(interval),
            })
            .reduce(PollingInterval::min);
        let effective_policy = interval.map_or_else(CrawlPolicy::manual, CrawlPolicy::interval);
        Self::new(feed_url, CrawlTargetState::Active { effective_policy })
    }

    pub fn is_active(&self) -> bool {
        matches!(self.state, CrawlTargetState::Active { .. })
    }

    /// The lifecycle event represented by the transition from `previous` to
    /// this target, if any.
    pub fn lifecycle_event(&self, previous: Option<&CrawlTarget>) -> Option<Event> {
        match (previous.map(|target| &target.state), &self.state) {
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

    fn log_lifecycle_event(event: &Event) {
        match event {
            Event::CrawlTargetActivated(event) => {
                info!(
                    feed_url = event.feed_url.as_str(),
                    policy = %event.policy.polling,
                    "crawl target activated"
                );
            }
            Event::CrawlTargetPolicyChanged(event) => {
                info!(
                    feed_url = event.feed_url.as_str(),
                    policy = %event.policy.polling,
                    "crawl target policy changed"
                );
            }
            Event::CrawlTargetDeactivated(event) => {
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
    event: SubEvent,
    occurred_at: DateTime<Utc>,
}

impl CrawlTargetProjInput {
    pub fn new(event: SubEvent, occurred_at: DateTime<Utc>) -> Self {
        Self { event, occurred_at }
    }
}

impl EventInput for CrawlTargetProjInput {
    const INTERESTS: &'static [EventType] = &[
        FeedSubscribedEvent::TYPE,
        SubscriptionChangedEvent::TYPE,
        FeedUnsubscribedEvent::TYPE,
    ];

    fn from_event(event: Event, occurred_at: DateTime<Utc>) -> ProcessorResult<Self> {
        match event {
            Event::FeedSubscribed(event) => Ok(Self::new(SubEvent::Subscribed(event), occurred_at)),
            Event::SubscriptionChanged(event) => {
                Ok(Self::new(SubEvent::Changed(event), occurred_at))
            }
            Event::FeedUnsubscribed(event) => {
                Ok(Self::new(SubEvent::Unsubscribed(event), occurred_at))
            }
            event => Err(ProcessorError::unexpected_input(
                "crawl target projection event",
                &event,
            )),
        }
    }
}

/// Projects subscription lifecycle events into the crawl target list.
#[derive(Debug, Clone)]
pub struct CrawlTargetProj;

impl CrawlTargetProj {
    pub fn new() -> Self {
        Self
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
    ) -> ProcessorResult<Vec<Event>> {
        let CrawlTargetProjInput { event, .. } = input;
        let feed_url = event.affected_feed_url();
        let previous = tx.find_crawl_target(feed_url).await?;
        let policies = tx.find_crawl_policies(feed_url).await?;
        let target = CrawlTarget::from_policies(feed_url.clone(), policies);
        tx.save_crawl_target_state(&target.feed_url, &target.state)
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
        Ok(event.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use synd_feed::types::FeedUrl;

    use crate::crawl::{
        policy::{CrawlPolicy, PollingInterval},
        target_list::{CrawlTarget, CrawlTargetState},
    };

    fn interval(duration: Duration) -> PollingInterval {
        PollingInterval::try_from(duration).unwrap()
    }

    fn feed_url() -> FeedUrl {
        FeedUrl::parse("https://example.com/feed.xml").unwrap()
    }

    #[test]
    fn crawl_target_decision_uses_shortest_interval_subscription() {
        let policies = vec![
            CrawlPolicy::interval(interval(Duration::from_hours(1))),
            CrawlPolicy::interval(interval(Duration::from_mins(10))),
            CrawlPolicy::manual(),
        ];

        let target = CrawlTarget::from_policies(feed_url(), policies);

        assert_eq!(
            target.state,
            CrawlTargetState::Active {
                effective_policy: CrawlPolicy::interval(interval(Duration::from_mins(10))),
            }
        );
    }

    #[test]
    fn crawl_target_decision_is_manual_when_all_subscriptions_are_manual() {
        let target = CrawlTarget::from_policies(feed_url(), vec![CrawlPolicy::manual()]);

        assert_eq!(
            target.state,
            CrawlTargetState::Active {
                effective_policy: CrawlPolicy::manual(),
            }
        );
    }

    #[test]
    fn crawl_target_decision_is_inactive_without_subscriptions() {
        let target = CrawlTarget::from_policies(feed_url(), Vec::new());

        assert_eq!(target.state, CrawlTargetState::Inactive);
    }
}
