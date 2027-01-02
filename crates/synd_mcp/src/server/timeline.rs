use client::{
    Excerpt,
    payload::{Connection, EntryPayload, ListTimelineEntriesInput, Pagination, Timeline},
};
use html::DefaultExcerptGenerator;
use rmcp::{Json, handler::server::wrapper::Parameters, tool, tool_router};

use super::McpServer;
use crate::error::ToolError;

#[tool_router(router = timeline_tools, vis = "pub(super)")]
impl McpServer {
    #[tool(
        description = "List one page of timelines in ascending name order with their IDs, names, filters, and latest entry change sequence numbers. Use an ID with list_timeline_entries.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_timelines(
        &self,
        Parameters(pagination): Parameters<Pagination>,
    ) -> Result<Json<Connection<Timeline>>, ToolError> {
        let timelines = self
            .session
            .client()
            .await?
            .list_timelines(pagination)
            .await?;
        Ok(Json(timelines))
    }

    #[tool(
        description = "List timeline entries newest first by entry.order_time, with plain-text excerpts, source feeds, and current subscriptions when available. When paging through a time range, repeat the same since and until bounds. To read an article, pass the HTTP or HTTPS href of an article link from entry.links to fetch_entry_body.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_timeline_entries(
        &self,
        Parameters(input): Parameters<ListTimelineEntriesInput>,
    ) -> Result<Json<Connection<EntryPayload<Excerpt>>>, ToolError> {
        let entries = self
            .session
            .client()
            .await?
            .list_timeline_entries(input)
            .await?;
        let generator = DefaultExcerptGenerator::new(200);
        Ok(Json(entries.map(|payload| payload.map_excerpt(&generator))))
    }
}
