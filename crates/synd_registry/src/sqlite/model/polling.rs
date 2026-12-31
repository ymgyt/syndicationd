#![expect(
    clippy::unused_self,
    reason = "Toasty generates an unused receiver for the Every variant accessor"
)]

use synd_domain::subscription::{self, CrawlPolicy, PollingInterval};
use toasty::Embed;

use crate::RegistryDbError;

/// Polling settings shared by pending requests, subscriptions and crawl targets.
#[derive(Debug, Clone, Copy, Embed)]
#[column(type = text)]
pub(crate) enum PollingPolicy {
    Never,
    Every { interval_seconds: i64 },
}

impl From<CrawlPolicy> for PollingPolicy {
    fn from(policy: CrawlPolicy) -> Self {
        match policy.polling {
            subscription::PollingPolicy::Never => Self::Never,
            subscription::PollingPolicy::Every(interval) => Self::Every {
                interval_seconds: interval.seconds(),
            },
        }
    }
}

impl TryFrom<PollingPolicy> for CrawlPolicy {
    type Error = RegistryDbError;

    fn try_from(policy: PollingPolicy) -> Result<Self, Self::Error> {
        let polling = match policy {
            PollingPolicy::Never => subscription::PollingPolicy::Never,
            PollingPolicy::Every { interval_seconds } => subscription::PollingPolicy::Every(
                PollingInterval::try_from(interval_seconds).map_err(RegistryDbError::permanent)?,
            ),
        };
        Ok(Self { polling })
    }
}
