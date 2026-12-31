use std::fmt;

use rand::distr::{Alphanumeric, SampleString};
use serde::{Deserialize, Serialize};
use synd_domain::feed::FeedUrl;
use synd_feed::feed::service::FeedFetchRequest;

use crate::crawl::{
    due::{CrawlDue, DueReason},
    request::CrawlRequestId,
    state::CrawlState,
};

/// One fetch selected by the scheduler for dispatch.
///
/// Crawl jobs live only for the duration of one fetch; durable facts about
/// the run are recorded as crawl results keyed by `job_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlJob {
    pub job_id: CrawlJobId,
    pub feed_url: FeedUrl,
    pub trigger: CrawlJobTrigger,
    pub request_ids: Vec<CrawlRequestId>,
}

impl From<CrawlDue> for CrawlJob {
    fn from(due: CrawlDue) -> Self {
        let (trigger, request_ids) = match due.reason {
            DueReason::Periodic => (CrawlJobTrigger::PeriodicDue, Vec::new()),
            DueReason::Retry => (CrawlJobTrigger::RetryDue, Vec::new()),
            DueReason::Requested(ids) => (CrawlJobTrigger::Requested, ids),
        };
        Self {
            job_id: CrawlJobId::generate(),
            feed_url: due.feed_url,
            trigger,
            request_ids,
        }
    }
}

impl CrawlJob {
    /// Builds the conditional fetch request for this job from the previous
    /// crawl state.
    pub(super) fn fetch_request(&self, previous_state: Option<&CrawlState>) -> FeedFetchRequest {
        let conditional = previous_state.map_or_default(|state| state.conditional.clone());
        FeedFetchRequest::new(self.feed_url.clone()).with_conditional(conditional)
    }
}

/// Public identity for one crawl job.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CrawlJobId(String);

impl CrawlJobId {
    pub fn generate() -> Self {
        Self(Alphanumeric.sample_string(&mut rand::rng(), 24))
    }

    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CrawlJobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Reason a crawl job was requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrawlJobTrigger {
    PeriodicDue,
    Requested,
    RetryDue,
}

impl CrawlJobTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PeriodicDue => "periodic_due",
            Self::Requested => "requested",
            Self::RetryDue => "retry_due",
        }
    }

    /// The worker queue lane that runs jobs with this trigger.
    pub fn queue_lane(self) -> CrawlJobQueueLane {
        match self {
            Self::Requested => CrawlJobQueueLane::Manual,
            Self::RetryDue => CrawlJobQueueLane::Retry,
            Self::PeriodicDue => CrawlJobQueueLane::Default,
        }
    }
}

impl fmt::Display for CrawlJobTrigger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Queue lane used to prioritize crawl job claiming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrawlJobQueueLane {
    Default,
    Manual,
    Retry,
}

impl CrawlJobQueueLane {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Manual => "manual",
            Self::Retry => "retry",
        }
    }
}

impl fmt::Display for CrawlJobQueueLane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
