use tracing::instrument;

use super::GraphqlRequest;
use crate::{
    Client, SyndApiError,
    payload::{
        Connection, CreateTimelineInput, CreateTimelineOutput, ListTimelineEntriesInput,
        ListTimelineEntriesOutput, ListTimelineEntryChangesOutput, Timeline, TimelineId,
    },
};

const TIMELINE_ENTRY_CHANGES_QUERY: &str = graphql!(
    operation: "timeline_entry_changes",
    fragments: ["timeline_entry", "feed", "subscription", "entry", "link"],
);
const TIMELINE_ENTRIES_QUERY: &str = graphql!(
    operation: "timeline_entries",
    fragments: ["timeline_entries_page", "timeline_entry", "feed", "subscription", "entry", "link"],
);
const TIMELINE_ENTRIES_IN_RANGE_QUERY: &str = graphql!(
    operation: "timeline_entries_in_range",
    fragments: ["timeline_entries_page", "timeline_entry", "feed", "subscription", "entry", "link"],
);
const LIST_TIMELINES_QUERY: &str = graphql!(operation: "list_timelines");
const CREATE_TIMELINE_MUTATION: &str = graphql!(operation: "create_timeline");

#[derive(Debug, serde::Serialize)]
struct ListTimelinesVariables {
    after: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
struct ListTimelinesData {
    feed_registry: Timelines,
}

#[derive(Debug, serde::Deserialize)]
struct Timelines {
    timelines: Connection<Timeline>,
}

#[derive(Debug, serde::Serialize)]
struct CreateTimelineVariables {
    input: CreateTimelineInput,
}

#[derive(Debug, serde::Deserialize)]
struct CreateTimelineData {
    create_timeline: CreateTimelineOutput,
}

#[derive(Debug, serde::Deserialize)]
struct TimelineQueryData<T> {
    output: TimelineQueryOutput<T>,
}

#[derive(Debug, serde::Deserialize)]
struct TimelineQueryOutput<T> {
    timeline: Option<T>,
}

#[derive(Debug, serde::Deserialize)]
struct TimelineEntries {
    entries: ListTimelineEntriesOutput,
}

#[derive(Debug, serde::Serialize)]
struct TimelineEntryChangesVariables {
    timeline_id: TimelineId,
    since: i64,
    first: i64,
}

#[derive(Debug, serde::Deserialize)]
struct TimelineEntryChanges {
    changes: ListTimelineEntryChangesOutput,
}

impl Client {
    /// Return all timelines in ascending name order.
    #[instrument(skip(self))]
    pub async fn list_timelines(&self) -> Result<Vec<Timeline>, SyndApiError> {
        let mut timelines = Vec::new();
        let mut after = None;
        loop {
            let data: ListTimelinesData = self
                .execute_graphql(&GraphqlRequest::new(
                    LIST_TIMELINES_QUERY,
                    ListTimelinesVariables { after },
                ))
                .await?;
            let page = data.feed_registry.timelines;
            timelines.extend(page.nodes);
            match page.page_info.next_cursor() {
                None => return Ok(timelines),
                Some(cursor) => after = Some(cursor.to_owned()),
            }
        }
    }

    #[instrument(skip(self))]
    pub async fn create_timeline(
        &self,
        input: CreateTimelineInput,
    ) -> Result<CreateTimelineOutput, SyndApiError> {
        let data: CreateTimelineData = self
            .execute_graphql(&GraphqlRequest::new(
                CREATE_TIMELINE_MUTATION,
                CreateTimelineVariables { input },
            ))
            .await?;
        Ok(data.create_timeline)
    }

    #[instrument(skip(self))]
    pub async fn list_timeline_entries(
        &self,
        request: ListTimelineEntriesInput,
    ) -> Result<ListTimelineEntriesOutput, SyndApiError> {
        // Older daemons reject unknown field arguments even when their values are null.
        let query = if request.has_time_range() {
            TIMELINE_ENTRIES_IN_RANGE_QUERY
        } else {
            TIMELINE_ENTRIES_QUERY
        };
        let data: TimelineQueryData<TimelineEntries> = self
            .execute_graphql(&GraphqlRequest::new(query, &request))
            .await?;
        let timeline = data
            .output
            .timeline
            .ok_or(SyndApiError::TimelineNotFound(request.timeline_id()))?;
        Ok(timeline.entries)
    }

    #[instrument(skip(self))]
    pub async fn list_timeline_entry_changes(
        &self,
        timeline_id: TimelineId,
        since: i64,
        first: i64,
    ) -> Result<ListTimelineEntryChangesOutput, SyndApiError> {
        let data: TimelineQueryData<TimelineEntryChanges> = self
            .execute_graphql(&GraphqlRequest::new(
                TIMELINE_ENTRY_CHANGES_QUERY,
                TimelineEntryChangesVariables {
                    timeline_id,
                    since,
                    first,
                },
            ))
            .await?;
        let timeline = data
            .output
            .timeline
            .ok_or(SyndApiError::TimelineNotFound(timeline_id))?;
        Ok(timeline.changes)
    }
}
