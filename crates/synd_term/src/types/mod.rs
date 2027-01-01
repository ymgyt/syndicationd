use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use synd_client::{Entry, FeedUrl, payload};
use synd_feed::types::{Category, FeedType, Requirement, SubscriptionLabels};
use synd_html::{DefaultHtmlConverter, Excerpt, ExcerptRequest, HtmlConverter};

use crate::ui;

mod time;
pub(crate) use time::format_local;
pub use time::{Time, TimeExt};

pub use synd_client::payload::{Link, PageInfo};

mod requirement_ext;
pub use requirement_ext::RequirementExt;

pub(crate) mod gh;

/// Preview shown in the subscription details.
#[derive(Debug, Clone)]
pub struct EntryPreview {
    pub entry: Entry,
    pub excerpt: Option<String>,
}

impl EntryPreview {
    pub(crate) fn date(&self) -> Option<Time> {
        self.entry
            .published_at()
            .or_else(|| self.entry.updated_at())
    }
}

impl From<Entry> for EntryPreview {
    fn from(entry: Entry) -> Self {
        let excerpt = [entry.summary(), entry.content()]
            .into_iter()
            .flatten()
            .find_map(|content| {
                let media_type = content
                    .content_type
                    .split(';')
                    .next()?
                    .trim()
                    .to_ascii_lowercase();
                if !media_type.starts_with("text/")
                    && !matches!(
                        media_type.as_str(),
                        "application/xhtml" | "application/xhtml+xml"
                    )
                {
                    return None;
                }
                let request = ExcerptRequest::builder()
                    .content(content.body.as_deref()?)
                    .media_type(&media_type)
                    .max_unicode_width(200)
                    .build();
                DefaultHtmlConverter
                    .excerpt(request)
                    .ok()
                    .map(Excerpt::into_text)
            });
        Self { entry, excerpt }
    }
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
    pub entries: Vec<EntryPreview>,
    pub authors: Vec<String>,
    pub crawl_policy: payload::CrawlPolicy,
    pub labels: SubscriptionLabels,
}

impl Feed {
    pub(crate) fn updated_at(&self) -> Option<Time> {
        self.updated.or_else(|| self.entries.first()?.date())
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

impl From<payload::Subscription> for Feed {
    fn from(subscription: payload::Subscription) -> Self {
        let feed = subscription.feed;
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
            entries: feed.entries.nodes.into_iter().map(Into::into).collect(),
            authors: feed
                .authors
                .into_iter()
                .filter_map(|author| author.name)
                .collect(),
            crawl_policy: subscription.crawl_policy,
            labels: subscription.labels,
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
            payload::PollingPolicy::Manual => ExportedPollingPolicy {
                kind: ExportedPollingPolicyKind::Manual,
                interval_seconds: None,
            },
            payload::PollingPolicy::Interval { seconds } => ExportedPollingPolicy {
                kind: ExportedPollingPolicyKind::Interval,
                interval_seconds: Some(seconds.get()),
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
                payload::PollingPolicyInput::Manual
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

impl From<payload::Subscription> for ExportedFeed {
    fn from(subscription: payload::Subscription) -> Self {
        Self {
            title: subscription.feed.title,
            url: subscription.feed.url,
            labels: subscription.labels,
            crawl_policy: Some(subscription.crawl_policy.into()),
        }
    }
}

impl TryFrom<ExportedFeed> for synd_client::payload::SubscribeFeedInput {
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

impl EntryExt for payload::Entry {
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
        let preview = EntryPreview::from(entry);
        assert_eq!(preview.excerpt.as_deref(), Some("Read this"));
    }
}
