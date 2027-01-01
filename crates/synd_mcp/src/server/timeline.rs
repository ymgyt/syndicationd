use client::{
    Rfc3339Time,
    payload::{self, Connection, EntryId, Feed, Pagination, TimelineEntriesRequest, TimelineId},
};
use html::DefaultExcerptGenerator;
use rmcp::{Json, handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::McpServer;
use crate::error::ToolError;

#[tool_router(router = timeline_tools, vis = "pub(super)")]
impl McpServer {
    #[tool(
        description = "List timelines with their IDs and names. Use an ID with list_timeline_entries.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_timelines(&self) -> Result<Json<ListTimelinesOutput>, ToolError> {
        let timelines = self.session.client().await?.list_timelines().await?;
        Ok(Json(timelines.into()))
    }

    #[tool(
        description = "List timeline entries newest first by orderTime, with titles, plain-text excerpts, article URLs, feeds, and publication times. When paging through a time range, repeat the same since and until bounds. To read an article, pass its url to fetch_entry_body.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_timeline_entries(
        &self,
        Parameters(input): Parameters<ListTimelineEntriesInput>,
    ) -> Result<Json<Connection<TimelineEntry>>, ToolError> {
        let generator = DefaultExcerptGenerator::new(input.max_unicode_width.unwrap_or(200));
        let request = TimelineEntriesRequest::from(input);
        let entries = self
            .session
            .client()
            .await?
            .fetch_timeline_entries(request)
            .await?;
        Ok(Json(
            entries.map(|entry| TimelineEntry::new(entry, &generator)),
        ))
    }
}

#[derive(Serialize, JsonSchema)]
struct ListTimelinesOutput {
    items: Vec<Timeline>,
}

impl From<Vec<payload::Timeline>> for ListTimelinesOutput {
    fn from(timelines: Vec<payload::Timeline>) -> Self {
        Self {
            items: timelines.into_iter().map(Timeline::from).collect(),
        }
    }
}

#[derive(Serialize, JsonSchema)]
struct Timeline {
    id: TimelineId,
    name: String,
}

impl From<payload::Timeline> for Timeline {
    fn from(timeline: payload::Timeline) -> Self {
        Self {
            id: timeline.id,
            name: timeline.name.to_string(),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
struct ListTimelineEntriesInput {
    /// ID returned by `list_timelines`.
    timeline_id: TimelineId,
    /// Include entries with `orderTime` at or after this RFC 3339 timestamp.
    #[schemars(with = "Option<String>", extend("format" = "date-time"))]
    since: Option<Rfc3339Time>,
    /// Include entries with `orderTime` before this RFC 3339 timestamp.
    #[schemars(with = "Option<String>", extend("format" = "date-time"))]
    until: Option<Rfc3339Time>,
    /// Maximum Unicode display width per excerpt. Defaults to 200.
    #[serde(rename = "maxUnicodeWidth")]
    max_unicode_width: Option<usize>,
    #[serde(flatten)]
    pagination: Pagination,
}

impl From<ListTimelineEntriesInput> for TimelineEntriesRequest {
    fn from(input: ListTimelineEntriesInput) -> Self {
        Self::builder()
            .timeline_id(input.timeline_id)
            .pagination(input.pagination)
            .maybe_since(input.since)
            .maybe_until(input.until)
            .build()
    }
}

/// An article in the timeline and the feed it came from.
#[derive(Serialize, JsonSchema)]
struct TimelineEntry {
    /// Stable ID assigned by synd to the entry.
    #[schemars(with = "String")]
    id: EntryId,
    title: Option<String>,
    excerpt: Option<String>,
    /// URL of the article on the publisher's website.
    url: Option<String>,
    feed: Feed,
    /// Publication time supplied by the feed, if available.
    #[schemars(with = "Option<String>", extend("format" = "date-time"))]
    published: Option<Rfc3339Time>,
    /// Sort time fixed when synd first sees the entry. Uses its publication time,
    /// update time, or first observation time, in that order.
    #[serde(rename = "orderTime")]
    #[schemars(with = "String", extend("format" = "date-time"))]
    order_time: Rfc3339Time,
}

impl TimelineEntry {
    fn new(entry: payload::Entry, generator: &DefaultExcerptGenerator) -> Self {
        let payload::Entry { article, feed } = entry;
        let article = article.map_excerpt(generator);
        let url = article.website_url().map(str::to_owned);
        let order_time = article.order_time();
        let (ctx, inner) = article.into_parts();
        Self {
            id: ctx.id,
            title: inner.title.map(|title| title.as_str().to_owned()),
            excerpt: inner.body.excerpt,
            url,
            feed: feed.into(),
            published: inner.published_at,
            order_time,
        }
    }
}
