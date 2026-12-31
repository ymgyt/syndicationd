use derive_more::From;
use jiff::Timestamp;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use strum::{Display, EnumDiscriminants, EnumString, IntoStaticStr};
use synd_domain::{EntryId, Subscription, SubscriptionId, feed::FeedUrl, timeline::TimelineName};

use crate::{
    crawl::{
        blob::BlobRef,
        job::{CrawlJob, CrawlJobId},
        policy::CrawlPolicy,
        request::CrawlRequestId,
    },
    feed::{Feed, FeedId},
    subscription::{SubscriberId, SubscriptionKey},
    timeline::{Filter, TimelineId},
};

/// A typed fact recorded in the registry event journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, From, EnumDiscriminants)]
#[serde(tag = "type")]
#[strum_discriminants(name(EventType))]
#[strum_discriminants(derive(Hash, Display, EnumString, IntoStaticStr))]
pub enum Event {
    #[serde(rename = "sub.subscription.requested")]
    #[strum_discriminants(strum(serialize = "sub.subscription.requested"))]
    SubscriptionRequested(SubscriptionRequestedEvent),
    #[serde(rename = "sub.feed.subscribed")]
    #[strum_discriminants(strum(serialize = "sub.feed.subscribed"))]
    Subscribed(SubscribedEvent),
    #[serde(rename = "sub.subscription.changed")]
    #[strum_discriminants(strum(serialize = "sub.subscription.changed"))]
    SubscriptionChanged(SubscriptionChangedEvent),
    #[serde(rename = "sub.feed.unsubscribed")]
    #[strum_discriminants(strum(serialize = "sub.feed.unsubscribed"))]
    Unsubscribed(UnsubscribedEvent),
    #[serde(rename = "crawl.target.activated")]
    #[strum_discriminants(strum(serialize = "crawl.target.activated"))]
    CrawlTargetActivated(CrawlTargetActivatedEvent),
    #[serde(rename = "crawl.target.policy_changed")]
    #[strum_discriminants(strum(serialize = "crawl.target.policy_changed"))]
    CrawlTargetPolicyChanged(CrawlTargetPolicyChangedEvent),
    #[serde(rename = "crawl.target.deactivated")]
    #[strum_discriminants(strum(serialize = "crawl.target.deactivated"))]
    CrawlTargetDeactivated(CrawlTargetDeactivatedEvent),
    #[serde(rename = "crawl.requested")]
    #[strum_discriminants(strum(serialize = "crawl.requested"))]
    CrawlRequested(CrawlRequestedEvent),
    #[serde(rename = "crawl.job.queued")]
    #[strum_discriminants(strum(serialize = "crawl.job.queued"))]
    CrawlJobQueued(CrawlJobQueuedEvent),
    #[serde(rename = "crawl.job.finished")]
    #[strum_discriminants(strum(serialize = "crawl.job.finished"))]
    CrawlJobFinished(CrawlJobFinishedEvent),
    #[serde(rename = "feed.fetched")]
    #[strum_discriminants(strum(serialize = "feed.fetched"))]
    FeedFetched(FeedFetchedEvent),
    #[serde(rename = "feed.discovered")]
    #[strum_discriminants(strum(serialize = "feed.discovered"))]
    FeedDiscovered(FeedDiscoveredEvent),
    #[serde(rename = "feed.changed")]
    #[strum_discriminants(strum(serialize = "feed.changed"))]
    FeedChanged(FeedChangedEvent),
    #[serde(rename = "entry.discovered")]
    #[strum_discriminants(strum(serialize = "entry.discovered"))]
    EntryDiscovered(EntryDiscoveredEvent),
    #[serde(rename = "entry.changed")]
    #[strum_discriminants(strum(serialize = "entry.changed"))]
    EntryChanged(EntryChangedEvent),
    #[serde(rename = "timeline.created")]
    #[strum_discriminants(strum(serialize = "timeline.created"))]
    TimelineCreated(TimelineCreatedEvent),
    #[serde(rename = "timeline.updated")]
    #[strum_discriminants(strum(serialize = "timeline.updated"))]
    TimelineUpdated(TimelineUpdatedEvent),
    #[serde(rename = "timeline.deleted")]
    #[strum_discriminants(strum(serialize = "timeline.deleted"))]
    TimelineDeleted(TimelineDeletedEvent),
    #[serde(rename = "timeline.changed")]
    #[strum_discriminants(strum(serialize = "timeline.changed"))]
    TimelineChanged(TimelineChangedEvent),
}

impl Event {
    pub fn event_type(&self) -> EventType {
        EventType::from(self)
    }
}

/// Event payload persisted in the registry journal.
pub trait RegistryEvent: Serialize + DeserializeOwned + Clone + Send + Sync + 'static {
    const TYPE: EventType;
}

/// Event categories a worker is interested in consuming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventInterests {
    types: Vec<EventType>,
}

impl EventInterests {
    pub fn new(types: impl Into<Vec<EventType>>) -> Self {
        Self {
            types: types.into(),
        }
    }

    pub fn empty() -> Self {
        Self::new(Vec::new())
    }

    pub fn types(&self) -> &[EventType] {
        &self.types
    }

    pub fn contains(&self, event_type: EventType) -> bool {
        self.types.contains(&event_type)
    }

    pub fn matches_any(&self, event_types: &[EventType]) -> bool {
        event_types
            .iter()
            .any(|event_type| self.contains(*event_type))
    }
}

/// A domain fact about the lifecycle of one feed subscription relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubEvent {
    /// The subscriber started subscribing to the feed.
    Subscribed(SubscribedEvent),
    /// An active subscription changed its registry-owned attributes.
    Changed(SubscriptionChangedEvent),
    /// The subscriber stopped subscribing to the feed.
    Unsubscribed(UnsubscribedEvent),
}

impl SubEvent {
    pub fn subscription(&self) -> &SubscriptionKey {
        match self {
            Self::Subscribed(event) => &event.subscription,
            Self::Changed(event) => &event.subscription,
            Self::Unsubscribed(event) => &event.subscription,
        }
    }

    pub fn affected_feed_url(&self) -> &FeedUrl {
        &self.subscription().feed_url
    }
}

/// A subscription relation was created and became active.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscribedEvent {
    pub subscription_id: SubscriptionId,
    pub feed_id: FeedId,
    pub subscribed_at: Timestamp,
}

impl From<&Subscription> for SubscribedEvent {
    fn from(subscription: &Subscription) -> Self {
        Self {
            subscription_id: subscription.id,
            feed_id: subscription.feed_id,
            subscribed_at: subscription.subscribed_at,
        }
    }
}

/// An active subscription was updated without ending the subscription.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionChangedEvent {
    pub subscription_id: SubscriptionId,
    pub feed_id: FeedId,
}

impl From<&Subscription> for SubscriptionChangedEvent {
    fn from(subscription: &Subscription) -> Self {
        Self {
            subscription_id: subscription.id,
            feed_id: subscription.feed_id,
        }
    }
}

/// A subscription relation was ended and is no longer active.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsubscribedEvent {
    pub subscription_id: SubscriptionId,
    pub feed_id: FeedId,
}

impl From<&Subscription> for UnsubscribedEvent {
    fn from(subscription: &Subscription) -> Self {
        Self {
            subscription_id: subscription.id,
            feed_id: subscription.feed_id,
        }
    }
}

/// A crawl target became active and should be considered by the scheduler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlTargetActivatedEvent {
    pub feed_url: FeedUrl,
    pub policy: CrawlPolicy,
}

impl CrawlTargetActivatedEvent {
    pub fn new(feed_url: FeedUrl, policy: CrawlPolicy) -> Self {
        Self { feed_url, policy }
    }
}

/// An active crawl target's effective policy changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlTargetPolicyChangedEvent {
    pub feed_url: FeedUrl,
    pub policy: CrawlPolicy,
}

impl CrawlTargetPolicyChangedEvent {
    pub fn new(feed_url: FeedUrl, policy: CrawlPolicy) -> Self {
        Self { feed_url, policy }
    }
}

/// A crawl target became inactive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlTargetDeactivatedEvent {
    pub feed_url: FeedUrl,
}

impl CrawlTargetDeactivatedEvent {
    pub fn new(feed_url: FeedUrl) -> Self {
        Self { feed_url }
    }
}

/// A crawl was explicitly requested for one feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlRequestedEvent {
    pub feed_url: FeedUrl,
}

impl CrawlRequestedEvent {
    pub fn new(feed_url: FeedUrl) -> Self {
        Self { feed_url }
    }
}

/// The dispatcher handed the job to the worker queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlJobQueuedEvent {
    pub job_id: CrawlJobId,
    pub feed_url: FeedUrl,
}

impl From<&CrawlJob> for CrawlJobQueuedEvent {
    fn from(job: &CrawlJob) -> Self {
        Self {
            job_id: job.job_id.clone(),
            feed_url: job.feed_url.clone(),
        }
    }
}

/// The job's HTTP result is available for completion processing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlJobFinishedEvent {
    pub job_id: CrawlJobId,
    pub request_ids: Vec<CrawlRequestId>,
}

/// A complete HTTP response was successfully parsed as a feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedFetchedEvent {
    pub job_id: CrawlJobId,
    pub feed_url: FeedUrl,
    pub fetched_at: Timestamp,
    pub body_blob: BlobRef,
}

/// The registry observed a feed for the first time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedDiscoveredEvent {
    pub feed_id: FeedId,
    pub feed_url: FeedUrl,
}

impl From<&Feed> for FeedDiscoveredEvent {
    fn from(feed: &Feed) -> Self {
        Self {
            feed_id: feed.id(),
            feed_url: feed.url().clone(),
        }
    }
}

/// The metadata of a known feed changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedChangedEvent {
    pub feed_id: FeedId,
    pub feed_url: FeedUrl,
}

impl From<&Feed> for FeedChangedEvent {
    fn from(feed: &Feed) -> Self {
        Self {
            feed_id: feed.id(),
            feed_url: feed.url().clone(),
        }
    }
}

/// An entry became known to the registry for the first time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryDiscoveredEvent {
    pub feed_url: FeedUrl,
    pub entry_id: EntryId,
}

impl EntryDiscoveredEvent {
    /// Creates an event for an entry first observed by the registry.
    pub fn new(feed_url: FeedUrl, entry_id: EntryId) -> Self {
        Self { feed_url, entry_id }
    }
}

/// The current state of a known entry changed after a feed source was applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryChangedEvent {
    pub feed_url: FeedUrl,
    pub entry_id: EntryId,
}

impl EntryChangedEvent {
    /// Creates an event for a changed entry observed by a feed source.
    pub fn new(feed_url: FeedUrl, entry_id: EntryId) -> Self {
        Self { feed_url, entry_id }
    }
}

/// A subscriber created a named timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineCreatedEvent {
    pub timeline_id: TimelineId,
    pub subscriber_id: SubscriberId,
    pub name: TimelineName,
    // Timelines created before filters were introduced included every entry.
    #[serde(default = "Filter::match_all")]
    pub filter: Filter,
}

/// New values of the timeline definition fields that actually changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineUpdatedEvent {
    pub timeline_id: TimelineId,
    pub subscriber_id: SubscriberId,
    pub name: Option<TimelineName>,
    pub filter: Option<Filter>,
}

/// A subscriber's timeline was logically deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineDeletedEvent {
    pub timeline_id: TimelineId,
    pub subscriber_id: SubscriberId,
}

/// Timeline membership changed for a subscriber.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineChangedEvent {
    pub subscriber_id: SubscriberId,
    pub affected_feeds: Vec<FeedUrl>,
    /// Empty for journal events written before timeline IDs were recorded.
    #[serde(default)]
    pub affected_timeline_ids: Vec<TimelineId>,
}

impl TimelineChangedEvent {
    pub fn new(
        subscriber_id: SubscriberId,
        affected_feeds: Vec<FeedUrl>,
        affected_timeline_ids: Vec<TimelineId>,
    ) -> Self {
        Self {
            subscriber_id,
            affected_feeds,
            affected_timeline_ids,
        }
    }
}

impl RegistryEvent for SubscriptionRequestedEvent {
    const TYPE: EventType = EventType::SubscriptionRequested;
}

impl RegistryEvent for SubscribedEvent {
    const TYPE: EventType = EventType::Subscribed;
}

impl RegistryEvent for SubscriptionChangedEvent {
    const TYPE: EventType = EventType::SubscriptionChanged;
}

impl RegistryEvent for UnsubscribedEvent {
    const TYPE: EventType = EventType::Unsubscribed;
}

impl RegistryEvent for CrawlTargetActivatedEvent {
    const TYPE: EventType = EventType::CrawlTargetActivated;
}

impl RegistryEvent for CrawlTargetPolicyChangedEvent {
    const TYPE: EventType = EventType::CrawlTargetPolicyChanged;
}

impl RegistryEvent for CrawlTargetDeactivatedEvent {
    const TYPE: EventType = EventType::CrawlTargetDeactivated;
}

impl RegistryEvent for CrawlRequestedEvent {
    const TYPE: EventType = EventType::CrawlRequested;
}

impl RegistryEvent for CrawlJobQueuedEvent {
    const TYPE: EventType = EventType::CrawlJobQueued;
}

impl RegistryEvent for CrawlJobFinishedEvent {
    const TYPE: EventType = EventType::CrawlJobFinished;
}

impl RegistryEvent for FeedFetchedEvent {
    const TYPE: EventType = EventType::FeedFetched;
}

impl RegistryEvent for FeedDiscoveredEvent {
    const TYPE: EventType = EventType::FeedDiscovered;
}

impl RegistryEvent for FeedChangedEvent {
    const TYPE: EventType = EventType::FeedChanged;
}

impl RegistryEvent for EntryDiscoveredEvent {
    const TYPE: EventType = EventType::EntryDiscovered;
}

impl RegistryEvent for EntryChangedEvent {
    const TYPE: EventType = EventType::EntryChanged;
}

impl RegistryEvent for TimelineChangedEvent {
    const TYPE: EventType = EventType::TimelineChanged;
}

impl RegistryEvent for TimelineCreatedEvent {
    const TYPE: EventType = EventType::TimelineCreated;
}

impl RegistryEvent for TimelineUpdatedEvent {
    const TYPE: EventType = EventType::TimelineUpdated;
}

impl RegistryEvent for TimelineDeletedEvent {
    const TYPE: EventType = EventType::TimelineDeleted;
}

/// A subscriber requested a feed. The subscription is not yet established.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionRequestedEvent {
    pub request_id: crate::subscription::SubscriptionRequestId,
}
