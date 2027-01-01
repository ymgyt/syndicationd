use client::{
    Excerpt,
    payload::{self, Connection, EntryPayload, Pagination, TimelineEntriesRequest, TimelineId},
};
use html::DefaultExcerptGenerator;
use jiff::Timestamp;
use rmcp::{Json, handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::McpServer;
use crate::error::ToolError;

#[tool_router(router = timeline_tools, vis = "pub(super)")]
impl McpServer {
    #[tool(
        description = "List timelines with their IDs, names, filters, and latest entry change sequence numbers. Use an ID with list_timeline_entries.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_timelines(&self) -> Result<Json<ListTimelinesOutput>, ToolError> {
        let items = self.session.client().await?.list_timelines().await?;
        Ok(Json(ListTimelinesOutput { items }))
    }

    #[tool(
        description = "List timeline entries newest first by entry.order_time, with plain-text excerpts, source feeds, and current subscriptions when available. When paging through a time range, repeat the same since and until bounds. To read an article, pass the HTTP or HTTPS href of an article link from entry.links to fetch_entry_body.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_timeline_entries(
        &self,
        Parameters(input): Parameters<ListTimelineEntriesInput>,
    ) -> Result<Json<Connection<EntryPayload<Excerpt>>>, ToolError> {
        let generator = DefaultExcerptGenerator::new(input.max_unicode_width.unwrap_or(200));
        let request = TimelineEntriesRequest::from(input);
        let entries = self
            .session
            .client()
            .await?
            .fetch_timeline_entries(request)
            .await?;
        Ok(Json(entries.map(|payload| EntryPayload {
            entry: payload.entry.map_excerpt(&generator),
            feed: payload.feed,
            subscription: payload.subscription,
        })))
    }
}

#[derive(Serialize, JsonSchema)]
struct ListTimelinesOutput {
    items: Vec<payload::Timeline>,
}

#[derive(Deserialize, JsonSchema)]
struct ListTimelineEntriesInput {
    /// ID returned by `list_timelines`.
    timeline_id: TimelineId,
    /// Include entries with `entry.order_time` at or after this RFC 3339 timestamp.
    #[schemars(with = "Option<String>", extend("format" = "date-time"))]
    since: Option<Timestamp>,
    /// Include entries with `entry.order_time` before this RFC 3339 timestamp.
    #[schemars(with = "Option<String>", extend("format" = "date-time"))]
    until: Option<Timestamp>,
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
