use chrono::{DateTime, Utc};

use crate::{
    crawl::{
        due::CrawlDueDecision,
        inflight::InflightCrawls,
        job::{CrawlJob, CrawlJobId},
    },
    error::RegistryDbResult,
    event::{
        CrawlJobFinishedEvent, CrawlRequestedEvent, CrawlTargetActivatedEvent,
        CrawlTargetDeactivatedEvent, CrawlTargetPolicyChangedEvent, EventInterests, RegistryEvent,
    },
    sqlite::db2,
};

/// Selects jobs from durable crawl facts on each scheduling pass.
pub(crate) struct CrawlScheduler {
    db: db2::Db,
}

/// Runtime observations supplied by the dispatcher for one pass.
pub(super) struct ScheduleContext<'a> {
    pub now: DateTime<Utc>,
    pub capacity: usize,
    pub inflight: &'a InflightCrawls,
}

/// Work remaining after selecting jobs for the available queue slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScheduleStatus {
    /// More jobs are due than the queue can accept.
    Pending,
    WaitUntil(DateTime<Utc>),
    Idle,
}

impl CrawlScheduler {
    pub(crate) fn new(db: db2::Db) -> Self {
        Self { db }
    }

    pub(super) fn interests() -> EventInterests {
        EventInterests::new(vec![
            CrawlTargetActivatedEvent::TYPE,
            CrawlTargetPolicyChangedEvent::TYPE,
            CrawlTargetDeactivatedEvent::TYPE,
            CrawlRequestedEvent::TYPE,
            CrawlJobFinishedEvent::TYPE,
        ])
    }

    pub(super) async fn schedule(
        &self,
        context: ScheduleContext<'_>,
    ) -> RegistryDbResult<(Vec<CrawlJob>, ScheduleStatus)> {
        let inputs = self.db.list_crawl_due_inputs().await?;
        // Completion wakes the dispatcher to re-evaluate inflight URLs.
        let decisions = inputs
            .iter()
            .filter(|input| !context.inflight.contains(&input.feed_url))
            .map(|input| input.evaluate(context.now));
        Ok(Self::select_jobs(&context, decisions))
    }

    fn select_jobs(
        context: &ScheduleContext<'_>,
        decisions: impl IntoIterator<Item = CrawlDueDecision>,
    ) -> (Vec<CrawlJob>, ScheduleStatus) {
        let mut dues = Vec::new();
        let mut next_due_at: Option<DateTime<Utc>> = None;
        for decision in decisions {
            match decision {
                CrawlDueDecision::Due(due) => dues.push(due),
                CrawlDueDecision::Wait(at) => {
                    next_due_at = Some(next_due_at.map_or(at, |next| next.min(at)));
                }
                CrawlDueDecision::Dormant => {}
            }
        }
        dues.sort_by_key(|due| (due.reason.dispatch_priority(), due.due_at));
        let status = if dues.len() > context.capacity {
            ScheduleStatus::Pending
        } else {
            next_due_at.map_or(ScheduleStatus::Idle, ScheduleStatus::WaitUntil)
        };
        let jobs = dues
            .into_iter()
            .take(context.capacity)
            .map(|due| {
                CrawlJob::new(
                    CrawlJobId::generate(),
                    due.feed_url,
                    due.reason.job_trigger(),
                    context.now,
                )
            })
            .collect();
        (jobs, status)
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use synd_feed::types::FeedUrl;

    use super::*;
    use crate::crawl::due::{CrawlDue, DueReason};

    fn select(
        decisions: Vec<CrawlDueDecision>,
        capacity: usize,
    ) -> (Vec<CrawlJob>, ScheduleStatus) {
        CrawlScheduler::select_jobs(
            &ScheduleContext {
                now: now(),
                capacity,
                inflight: &InflightCrawls::new(),
            },
            decisions,
        )
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 7, 4, 12, 0, 0).unwrap()
    }

    fn due(name: &str, reason: DueReason, due_at: DateTime<Utc>) -> CrawlDueDecision {
        CrawlDueDecision::Due(CrawlDue {
            feed_url: FeedUrl::parse(&format!("https://example.com/{name}.xml")).unwrap(),
            due_at,
            reason,
        })
    }

    #[test]
    fn orders_by_priority_then_due_time() {
        let (jobs, status) = select(
            vec![
                due("periodic", DueReason::Periodic, now()),
                due("manual", DueReason::Manual, now()),
                due(
                    "retry-late",
                    DueReason::Retry,
                    now() - chrono::Duration::seconds(1),
                ),
                due(
                    "retry-early",
                    DueReason::Retry,
                    now() - chrono::Duration::seconds(10),
                ),
            ],
            4,
        );

        let names = jobs
            .iter()
            .map(|job| job.feed_url.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "https://example.com/manual.xml",
                "https://example.com/retry-early.xml",
                "https://example.com/retry-late.xml",
                "https://example.com/periodic.xml",
            ]
        );
        assert_eq!(status, ScheduleStatus::Idle);
    }

    #[test]
    fn truncates_and_reports_saturation_beyond_capacity() {
        let (jobs, status) = select(
            vec![
                due("a", DueReason::Periodic, now()),
                due("b", DueReason::Periodic, now()),
                due("c", DueReason::Periodic, now()),
            ],
            2,
        );

        assert_eq!(jobs.len(), 2);
        assert_eq!(status, ScheduleStatus::Pending);
    }

    #[test]
    fn tracks_earliest_wait_instant() {
        let early = now() + chrono::Duration::minutes(10);
        let late = now() + chrono::Duration::hours(1);
        let (jobs, status) = select(
            vec![
                CrawlDueDecision::Wait(late),
                CrawlDueDecision::Wait(early),
                CrawlDueDecision::Dormant,
            ],
            4,
        );

        assert_eq!(jobs.as_slice(), &[]);
        assert_eq!(status, ScheduleStatus::WaitUntil(early));
    }

    #[test]
    fn pending_takes_precedence_over_future_due_time() {
        let (jobs, status) = select(
            vec![
                due("a", DueReason::Periodic, now()),
                CrawlDueDecision::Wait(now() + chrono::Duration::hours(1)),
            ],
            0,
        );
        assert_eq!(jobs.as_slice(), &[]);
        assert_eq!(status, ScheduleStatus::Pending);
    }
}
