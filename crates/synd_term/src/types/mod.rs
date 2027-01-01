use client::{Entry, Excerpt, FeedUrl, payload};
use domain::legacy::{Category, Requirement};
use feed::types::{FeedType, SubscriptionLabels};
use html::DefaultExcerptGenerator;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ui;

mod time;
pub(crate) use time::format_local;
pub use time::{Time, TimeExt};

pub use client::payload::{Link, PageInfo};

mod requirement_ext;
pub use requirement_ext::RequirementExt;

pub(crate) mod gh;

/// Keep only the plain text used by the subscription and timeline views.
fn preview(entry: Entry) -> Entry<Excerpt> {
    const GENERATOR: DefaultExcerptGenerator = DefaultExcerptGenerator::new(200);
    entry.map_excerpt(&GENERATOR)
}

pub(crate) fn preview_entry(entry: payload::Entry) -> payload::Entry<Excerpt> {
    payload::Entry {
        article: preview(entry.article),
        feed: entry.feed,
    }
}

pub(crate) fn preview_change(change: payload::TimelineChange) -> payload::TimelineChange<Excerpt> {
    match change {
        payload::TimelineChange::Upsert { entry } => payload::TimelineChange::Upsert {
            entry: Box::new(preview_entry(*entry)),
        },
        payload::TimelineChange::Remove { entry_id } => {
            payload::TimelineChange::Remove { entry_id }
        }
    }
}

pub(crate) fn display_date(entry: &Entry<Excerpt>) -> Option<Time> {
    entry.published_at().or_else(|| entry.updated_at())
}

#[derive(Debug, Clone)]
pub struct Feed {
    pub subscription_id: payload::SubscriptionId,
    pub feed_type: Option<FeedType>,
    pub title: Option<String>,
    pub url: FeedUrl,
    pub updated: Option<Time>,
    pub links: Vec<Link>,
    pub website_url: Option<String>,
    pub description: Option<String>,
    pub generator: Option<String>,
    pub entries: Vec<Entry<Excerpt>>,
    pub authors: Vec<String>,
    pub crawl_policy: payload::CrawlPolicy,
    pub labels: SubscriptionLabels,
}

impl Feed {
    pub(crate) fn updated_at(&self) -> Option<Time> {
        self.updated.or_else(|| display_date(self.entries.first()?))
    }

    pub fn requirement(&self) -> Requirement {
        self.labels.requirement().unwrap_or(ui::DEFAULT_REQUIREMENT)
    }

    pub fn category(&self) -> Category<'static> {
        self.labels
            .category()
            .unwrap_or_else(|| ui::default_category().clone())
    }
}

impl From<payload::SubscriptionPayload> for Feed {
    fn from(payload: payload::SubscriptionPayload) -> Self {
        let payload::SubscriptionPayload { subscription, feed } = payload;
        Self {
            subscription_id: subscription.id,
            feed_type: feed.feed_type.try_into().ok(),
            title: feed.title,
            url: feed.url,
            updated: feed.updated_at,
            links: feed.links,
            website_url: feed.website_url,
            description: feed.description,
            generator: feed.generator.map(|generator| generator.content),
            entries: feed.entries.nodes.into_iter().map(preview).collect(),
            authors: feed
                .authors
                .into_iter()
                .filter_map(|author| author.name)
                .collect(),
            crawl_policy: subscription.attrs.crawl_policy,
            labels: subscription.attrs.labels.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(from = "ImportedFeed")]
#[schemars(!from)]
pub struct ExportedFeed {
    pub title: Option<String>,
    pub url: FeedUrl,
    #[serde(default)]
    pub labels: SubscriptionLabels,
    #[serde(default)]
    pub crawl_policy: Option<ExportedCrawlPolicy>,
}

/// Also reads subscription files exported before labels were introduced.
#[derive(Deserialize)]
struct ImportedFeed {
    title: Option<String>,
    url: FeedUrl,
    labels: Option<SubscriptionLabels>,
    category: Option<Category<'static>>,
    requirement: Option<Requirement>,
    crawl_policy: Option<ExportedCrawlPolicy>,
}

impl From<ImportedFeed> for ExportedFeed {
    fn from(feed: ImportedFeed) -> Self {
        let labels = feed.labels.unwrap_or_else(|| {
            let mut labels = SubscriptionLabels::default();
            if let Some(category) = feed.category {
                labels.set_category(category);
            }
            if let Some(requirement) = feed.requirement {
                labels.set_requirement(requirement);
            }
            labels
        });
        Self {
            title: feed.title,
            url: feed.url,
            labels,
            crawl_policy: feed.crawl_policy,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportedCrawlPolicy {
    pub polling: ExportedPollingPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportedPollingPolicy {
    pub kind: ExportedPollingPolicyKind,
    pub interval_seconds: Option<i64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExportedPollingPolicyKind {
    Manual,
    Interval,
}

#[derive(Debug, thiserror::Error)]
pub enum ExportedPollingPolicyError {
    #[error("intervalSeconds must be omitted for a MANUAL polling policy")]
    UnexpectedInterval,
    #[error("intervalSeconds is required for an INTERVAL polling policy")]
    MissingInterval,
    #[error(transparent)]
    InvalidInterval(#[from] payload::InvalidPollingInterval),
}

impl From<payload::CrawlPolicy> for ExportedCrawlPolicy {
    fn from(value: payload::CrawlPolicy) -> Self {
        let polling = match value.polling {
            payload::PollingPolicy::Never => ExportedPollingPolicy {
                kind: ExportedPollingPolicyKind::Manual,
                interval_seconds: None,
            },
            payload::PollingPolicy::Every(interval) => ExportedPollingPolicy {
                kind: ExportedPollingPolicyKind::Interval,
                interval_seconds: Some(interval.seconds()),
            },
        };
        Self { polling }
    }
}

impl TryFrom<ExportedCrawlPolicy> for payload::CrawlPolicyInput {
    type Error = ExportedPollingPolicyError;

    fn try_from(value: ExportedCrawlPolicy) -> Result<Self, Self::Error> {
        let polling = match value.polling.kind {
            ExportedPollingPolicyKind::Manual if value.polling.interval_seconds.is_none() => {
                payload::PollingPolicyInput::Manual {}
            }
            ExportedPollingPolicyKind::Manual => {
                return Err(ExportedPollingPolicyError::UnexpectedInterval);
            }
            ExportedPollingPolicyKind::Interval => {
                let seconds = value
                    .polling
                    .interval_seconds
                    .ok_or(ExportedPollingPolicyError::MissingInterval)?
                    .try_into()?;
                payload::PollingPolicyInput::Interval { seconds }
            }
        };
        Ok(Self { polling })
    }
}

impl From<payload::SubscriptionPayload> for ExportedFeed {
    fn from(payload: payload::SubscriptionPayload) -> Self {
        let payload::SubscriptionPayload { subscription, feed } = payload;
        Self {
            title: feed.title,
            url: feed.url,
            labels: subscription.attrs.labels.into(),
            crawl_policy: Some(subscription.attrs.crawl_policy.into()),
        }
    }
}

impl TryFrom<ExportedFeed> for client::payload::SubscribeFeedInput {
    type Error = ExportedPollingPolicyError;

    fn try_from(feed: ExportedFeed) -> Result<Self, Self::Error> {
        Ok(Self {
            url: feed.url,
            labels: feed.labels,
            crawl_policy: feed.crawl_policy.map(TryInto::try_into).transpose()?,
        })
    }
}

pub trait EntryExt {
    fn requirement(&self) -> Requirement;
    fn category(&self) -> Category<'static>;
}

impl<B> EntryExt for payload::Entry<B> {
    fn requirement(&self) -> Requirement {
        self.feed
            .subscription
            .as_ref()
            .and_then(|subscription| subscription.labels.requirement())
            .unwrap_or(ui::DEFAULT_REQUIREMENT)
    }

    fn category(&self) -> Category<'static> {
        self.feed
            .subscription
            .as_ref()
            .and_then(|subscription| subscription.labels.category())
            .unwrap_or_else(|| ui::default_category().clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_preview_uses_inline_html_when_summary_has_no_text() {
        let entry: Entry = serde_json::from_value(serde_json::json!({
            "id": "0000000000000000000000000000000000000000000000000000000000000001",
            "feed_id": "00000000-0000-0000-0000-000000000001",
            "order_time": "2026-01-01T00:00:00Z",
            "authors": [], "links": [], "categories": [],
            "summary": { "content_type": "text/html", "body": "<br>" },
            "content": { "content_type": "text/html", "body": "<p>Read <b>this</b></p>" }
        }))
        .unwrap();
        let preview = preview(entry);
        assert_eq!(preview.body().excerpt.as_deref(), Some("Read this"));
    }
}
