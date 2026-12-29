use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use crate::{
    crawl::{
        due::{CrawlDue, CrawlDueDecision, CrawlDueInput, DueReason},
        inflight::InflightCrawls,
        job::CrawlJob,
    },
    error::RegistryDbResult,
    event::{
        CrawlRequestedEvent, CrawlTargetActivatedEvent, CrawlTargetDeactivatedEvent,
        CrawlTargetPolicyChangedEvent, EventInterests, FeedFetchedEvent, RegistryEvent,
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
            FeedFetchedEvent::TYPE,
        ])
    }

    pub(super) async fn schedule(
        &self,
        context: ScheduleContext<'_>,
    ) -> RegistryDbResult<(Vec<CrawlJob>, ScheduleStatus)> {
        let (mut targets, requests, mut states) = self
            .db
            .with_read_tx(async |tx| -> RegistryDbResult<_> {
                let targets = tx.active_crawl_targets().await?;
                let requests = tx.pending_crawl_requests().await?;
                let urls = targets
                    .iter()
                    .map(|target| &target.feed_url)
                    .collect::<Vec<_>>();
                let states = tx.find_crawl_states(&urls).await?;
                Ok((targets, requests, states))
            })
            .await?;
        let mut pending = BTreeMap::new();
        for request in requests {
            let (due_at, ids) = pending
                .entry(request.url)
                .or_insert_with(|| (request.requested_at, Vec::new()));
            *due_at = (*due_at).min(request.requested_at);
            ids.push(request.id);
        }
        // A request schedules its URL independently and takes precedence over polling.
        targets.retain(|target| !pending.contains_key(&target.feed_url));
        let requested = pending
            .into_iter()
            .filter(|(url, _)| !context.inflight.contains(url))
            .map(|(feed_url, (due_at, ids))| {
                CrawlDueDecision::Due(CrawlDue {
                    feed_url,
                    due_at,
                    reason: DueReason::Requested(ids),
                })
            });
        let polling = targets
            .into_iter()
            .filter(|target| !context.inflight.contains(&target.feed_url))
            .filter_map(|target| {
                let state = states.remove(&target.feed_url);
                CrawlDueInput::from_target(target, state)
            })
            .map(|input| input.evaluate(context.now));
        let decisions = requested.chain(polling);
        Ok(Self::select_jobs(decisions, context.capacity))
    }

    fn select_jobs(
        decisions: impl IntoIterator<Item = CrawlDueDecision>,
        capacity: usize,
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
        let status = if dues.len() > capacity {
            ScheduleStatus::Pending
        } else {
            next_due_at.map_or(ScheduleStatus::Idle, ScheduleStatus::WaitUntil)
        };
        let jobs = dues
            .into_iter()
            .take(capacity)
            .map(CrawlJob::from)
            .collect();
        (jobs, status)
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use synd_feed::types::FeedUrl;

    use super::*;
    use crate::CrawlRequestId;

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
        let (jobs, status) = CrawlScheduler::select_jobs(
            vec![
                due("periodic", DueReason::Periodic, now()),
                due(
                    "manual",
                    DueReason::Requested(vec![CrawlRequestId::generate()]),
                    now(),
                ),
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
        let (jobs, status) = CrawlScheduler::select_jobs(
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
        let (jobs, status) = CrawlScheduler::select_jobs(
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
        let (jobs, status) = CrawlScheduler::select_jobs(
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
