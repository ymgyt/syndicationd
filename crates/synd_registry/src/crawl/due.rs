use std::{fmt, time::Duration};

use jiff::Timestamp;
use synd_domain::{feed::FeedUrl, subscription::PollingPolicy};

use crate::crawl::{
    request::CrawlRequestId,
    state::CrawlState,
    target_list::{CrawlTarget, CrawlTargetState},
};

/// Base delay applied to the first crawl retry after a failure.
const RETRY_BACKOFF_BASE: Duration = Duration::from_mins(1);

/// Exponent cap keeping the retry backoff below `60s * 2^8` (~4.3h).
const RETRY_BACKOFF_MAX_EXPONENT: u32 = 8;

/// Why a feed's next crawl is due.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DueReason {
    Periodic,
    Requested(Vec<CrawlRequestId>),
    Retry,
}

impl DueReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Periodic => "periodic",
            Self::Requested(_) => "requested",
            Self::Retry => "retry",
        }
    }

    /// Dispatch precedence: one-off requests first, then retries, then periodic dues.
    pub fn dispatch_priority(&self) -> u8 {
        match self {
            Self::Requested(_) => 0,
            Self::Retry => 1,
            Self::Periodic => 2,
        }
    }
}

impl fmt::Display for DueReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Durable facts one active crawl target's next crawl is derived from.
///
/// Schedules are not persisted: every scheduler pass re-reads these facts
/// and evaluates them, so restarts and missed wakes recover by themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlDueInput {
    pub feed_url: FeedUrl,
    pub polling: PollingPolicy,
    pub state: Option<CrawlState>,
}

/// The scheduler's decision for one feed at one instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrawlDueDecision {
    Due(CrawlDue),
    /// Not due yet; the instant it becomes due.
    Wait(Timestamp),
    /// Nothing schedules this feed (manual-only policy, no pending request).
    Dormant,
}

/// A feed selected as due for crawling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlDue {
    pub feed_url: FeedUrl,
    pub due_at: Timestamp,
    pub reason: DueReason,
}

impl CrawlDueInput {
    pub(super) fn from_target(target: CrawlTarget, state: Option<CrawlState>) -> Option<Self> {
        let CrawlTargetState::Active { effective_policy } = target.state else {
            return None;
        };
        Some(Self {
            feed_url: target.feed_url,
            polling: effective_policy.polling,
            state,
        })
    }

    /// The next periodic fetch follows the last crawl, with failures retried
    /// on a capped exponential backoff that honors `Retry-After`.
    pub fn evaluate(&self, now: Timestamp) -> CrawlDueDecision {
        let PollingPolicy::Every(interval) = self.polling else {
            return CrawlDueDecision::Dormant;
        };
        let Some(state) = &self.state else {
            // Never crawled: due immediately.
            return CrawlDueDecision::Due(CrawlDue {
                feed_url: self.feed_url.clone(),
                due_at: now,
                reason: DueReason::Periodic,
            });
        };

        let interval = Duration::from(interval);
        let finished_at = state.last.finished_at;
        let (next, reason) = if state.last.is_normal() {
            let next = finished_at.checked_add(interval).unwrap_or(Timestamp::MAX);
            (next, DueReason::Periodic)
        } else {
            // Retry never waits longer than the regular cadence.
            let delay = retry_backoff(state.health.failure_streak.value()).min(interval);
            let mut next = finished_at.checked_add(delay).unwrap_or(Timestamp::MAX);
            if let Some(retry_after) = state.last.retry_after {
                next = next.max(retry_after);
            }
            (next, DueReason::Retry)
        };

        if next <= now {
            CrawlDueDecision::Due(CrawlDue {
                feed_url: self.feed_url.clone(),
                due_at: next,
                reason,
            })
        } else {
            CrawlDueDecision::Wait(next)
        }
    }
}

/// Exponential retry backoff derived from the consecutive failure count.
fn retry_backoff(failure_streak: u64) -> Duration {
    let exponent = failure_streak
        .saturating_sub(1)
        .min(u64::from(RETRY_BACKOFF_MAX_EXPONENT));
    RETRY_BACKOFF_BASE * 2u32.pow(u32::try_from(exponent).expect("exponent is capped"))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use synd_feed::feed::service::{FeedConditionalFetch, FeedParseErrorKind};

    use super::*;
    use crate::crawl::state::{CrawlHealth, CrawlStateError, FailureStreak, LastCrawlResult};

    fn now() -> Timestamp {
        "2026-07-04T12:00:00Z".parse().unwrap()
    }

    fn feed_url() -> FeedUrl {
        FeedUrl::parse("https://example.com/feed.xml").unwrap()
    }

    fn interval_policy(duration: Duration) -> PollingPolicy {
        PollingPolicy::Every(duration.try_into().unwrap())
    }

    fn input(polling: PollingPolicy, state: Option<CrawlState>) -> CrawlDueInput {
        CrawlDueInput {
            feed_url: feed_url(),
            polling,
            state,
        }
    }

    fn normal_state(finished_at: Timestamp) -> CrawlState {
        CrawlState {
            feed_url: feed_url(),
            last: LastCrawlResult::normal(finished_at, finished_at, None, None),
            health: CrawlHealth::healthy(),
            conditional: FeedConditionalFetch::default(),
        }
    }

    fn failed_state(failure_streak: u64, retry_after: Option<Timestamp>) -> CrawlState {
        CrawlState {
            feed_url: feed_url(),
            last: LastCrawlResult::abnormal(
                now(),
                now(),
                None,
                CrawlStateError::parse(FeedParseErrorKind::InvalidFeed),
                retry_after,
            ),
            health: CrawlHealth {
                failure_streak: FailureStreak::new(failure_streak),
            },
            conditional: FeedConditionalFetch::default(),
        }
    }

    #[test]
    fn manual_policy_without_request_is_dormant() {
        let decision = input(PollingPolicy::Never, None).evaluate(now());

        assert_eq!(decision, CrawlDueDecision::Dormant);
    }

    #[test]
    fn never_crawled_interval_target_is_due_now() {
        let decision = input(interval_policy(Duration::from_hours(1)), None).evaluate(now());

        assert_eq!(
            decision,
            CrawlDueDecision::Due(CrawlDue {
                feed_url: feed_url(),
                due_at: now(),
                reason: DueReason::Periodic,
            })
        );
    }

    #[test]
    fn next_periodic_crawl_follows_last_finish() {
        let finished_at = now() - Duration::from_secs(1);
        let interval = Duration::from_secs(2);
        let decision =
            input(interval_policy(interval), Some(normal_state(finished_at))).evaluate(now());

        assert_eq!(decision, CrawlDueDecision::Wait(finished_at + interval));
    }

    #[test]
    fn periodic_crawl_waits_at_the_timestamp_limit_on_overflow() {
        let interval = Duration::from_secs(i64::MAX.cast_unsigned());
        let decision = input(interval_policy(interval), Some(normal_state(now()))).evaluate(now());

        assert_eq!(decision, CrawlDueDecision::Wait(Timestamp::MAX));
    }

    #[test]
    fn retry_waits_at_the_timestamp_limit_on_overflow() {
        let finished_at = Timestamp::MAX - Duration::from_secs(1);
        let mut state = failed_state(1, None);
        state.last.finished_at = finished_at;
        let decision =
            input(interval_policy(Duration::from_hours(1)), Some(state)).evaluate(finished_at);

        assert_eq!(decision, CrawlDueDecision::Wait(Timestamp::MAX));
    }

    #[test]
    fn elapsed_interval_is_due_at_its_instant() {
        let finished_at = now() - Duration::from_hours(2);
        let decision = input(
            interval_policy(Duration::from_hours(1)),
            Some(normal_state(finished_at)),
        )
        .evaluate(now());

        assert_eq!(
            decision,
            CrawlDueDecision::Due(CrawlDue {
                feed_url: feed_url(),
                due_at: finished_at + Duration::from_hours(1),
                reason: DueReason::Periodic,
            })
        );
    }

    #[test]
    fn failed_crawl_retries_with_backoff() {
        // streak 3 -> 60s * 2^2 = 240s
        let decision = input(
            interval_policy(Duration::from_hours(1)),
            Some(failed_state(3, None)),
        )
        .evaluate(now() + Duration::from_secs(300));

        assert_eq!(
            decision,
            CrawlDueDecision::Due(CrawlDue {
                feed_url: feed_url(),
                due_at: now() + Duration::from_secs(240),
                reason: DueReason::Retry,
            })
        );
    }

    #[test]
    fn retry_backoff_is_capped_by_polling_interval() {
        let decision = input(
            interval_policy(Duration::from_mins(2)),
            Some(failed_state(10, None)),
        )
        .evaluate(now() + Duration::from_mins(3));

        assert_eq!(
            decision,
            CrawlDueDecision::Due(CrawlDue {
                feed_url: feed_url(),
                due_at: now() + Duration::from_mins(2),
                reason: DueReason::Retry,
            })
        );
    }

    #[test]
    fn retry_honors_retry_after() {
        let retry_after = now() + Duration::from_hours(3);
        let decision = input(
            interval_policy(Duration::from_hours(1)),
            Some(failed_state(1, Some(retry_after))),
        )
        .evaluate(now());

        assert_eq!(decision, CrawlDueDecision::Wait(retry_after));
    }

    #[test]
    fn retry_backoff_growth_is_capped() {
        assert_eq!(retry_backoff(0), RETRY_BACKOFF_BASE);
        assert_eq!(retry_backoff(1), RETRY_BACKOFF_BASE);
        assert_eq!(retry_backoff(2), RETRY_BACKOFF_BASE * 2);
        assert_eq!(
            retry_backoff(100),
            RETRY_BACKOFF_BASE * 2u32.pow(RETRY_BACKOFF_MAX_EXPONENT)
        );
    }
}
