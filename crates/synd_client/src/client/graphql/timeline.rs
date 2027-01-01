use tracing::{instrument, warn};

use super::{GraphqlOutcome, GraphqlRequest};
use crate::{
    Client, SyndApiError,
    payload::{
        CreateTimelineInput, CreateTimelinePayload, PageInfo, Timeline, TimelineChangesPayload,
        TimelineEntriesRequest, TimelineEntryConnection, TimelineId,
    },
};

const TIMELINE_CHANGES_QUERY: &str = concat!(
    include_str!("query/timeline_changes.gql"),
    include_str!("query/timeline_entry.gql")
);
const TIMELINE_ENTRIES_QUERY: &str = concat!(
    include_str!("query/timeline_entries.gql"),
    include_str!("query/timeline_entries_page.gql"),
    include_str!("query/timeline_entry.gql"),
);
const TIMELINE_ENTRIES_IN_RANGE_QUERY: &str = concat!(
    include_str!("query/timeline_entries_in_range.gql"),
    include_str!("query/timeline_entries_page.gql"),
    include_str!("query/timeline_entry.gql"),
);
const LIST_TIMELINES_QUERY: &str = include_str!("query/list_timelines.gql");
const CREATE_TIMELINE_MUTATION: &str = include_str!("query/create_timeline.gql");

#[derive(Debug, serde::Serialize)]
struct ListTimelinesVariables {
    after: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListTimelinesData {
    feed_registry: Timelines,
}

#[derive(Debug, serde::Deserialize)]
struct Timelines {
    timelines: TimelineConnection,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TimelineConnection {
    nodes: Vec<Timeline>,
    page_info: PageInfo,
}

#[derive(Debug, serde::Serialize)]
struct CreateTimelineVariables {
    input: CreateTimelineInput,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateTimelineData {
    create_timeline: CreateTimelinePayload,
}

#[derive(Debug, serde::Deserialize)]
struct TimelineQueryData<T> {
    output: TimelineQueryOutput<T>,
}

#[derive(Debug, serde::Deserialize)]
struct TimelineQueryOutput<T> {
    timeline: Option<T>,
}

impl<T> GraphqlOutcome<TimelineQueryData<T>> {
    fn require_timeline(self, timeline_id: TimelineId) -> Result<T, SyndApiError> {
        let data = match self {
            Self::Partial { data, errors } if data.output.timeline.is_some() => {
                warn!(?errors, "GraphQL query returned partial errors");
                data
            }
            outcome => outcome.require_complete()?,
        };
        data.output
            .timeline
            .ok_or(SyndApiError::TimelineNotFound(timeline_id))
    }
}

#[derive(Debug, serde::Deserialize)]
struct TimelineEntries {
    entries: TimelineEntryConnection,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TimelineChangesVariables {
    timeline_id: TimelineId,
    since: i64,
    first: i64,
}

#[derive(Debug, serde::Deserialize)]
struct TimelineChanges {
    changes: TimelineChangesPayload,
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
                .await?
                .require_complete()?;
            let page = data.feed_registry.timelines;
            timelines.extend(page.nodes);
            match page.page_info {
                PageInfo::Complete { .. } => return Ok(timelines),
                PageInfo::More { next_cursor } => after = Some(next_cursor),
            }
        }
    }

    #[instrument(skip(self))]
    pub async fn create_timeline(
        &self,
        input: CreateTimelineInput,
    ) -> Result<CreateTimelinePayload, SyndApiError> {
        let data: CreateTimelineData = self
            .execute_graphql(&GraphqlRequest::new(
                CREATE_TIMELINE_MUTATION,
                CreateTimelineVariables { input },
            ))
            .await?
            .require_complete()?;
        Ok(data.create_timeline)
    }

    #[instrument(skip(self))]
    pub async fn fetch_timeline_entries(
        &self,
        request: TimelineEntriesRequest,
    ) -> Result<TimelineEntryConnection, SyndApiError> {
        if let Some(width @ 1001..) = request.max_unicode_width() {
            return Err(SyndApiError::InvalidExcerptWidth(width));
        }
        // Older daemons reject unknown field arguments even when their values are null.
        let query = if request.has_time_range() {
            TIMELINE_ENTRIES_IN_RANGE_QUERY
        } else {
            TIMELINE_ENTRIES_QUERY
        };
        let timeline = self
            .execute_graphql::<_, TimelineQueryData<TimelineEntries>>(&GraphqlRequest::new(
                query, &request,
            ))
            .await?
            .require_timeline(request.timeline_id())?;
        Ok(timeline.entries)
    }

    #[instrument(skip(self))]
    pub async fn fetch_timeline_changes(
        &self,
        timeline_id: TimelineId,
        since: i64,
        first: i64,
    ) -> Result<TimelineChangesPayload, SyndApiError> {
        let timeline = self
            .execute_graphql::<_, TimelineQueryData<TimelineChanges>>(&GraphqlRequest::new(
                TIMELINE_CHANGES_QUERY,
                TimelineChangesVariables {
                    timeline_id,
                    since,
                    first,
                },
            ))
            .await?
            .require_timeline(timeline_id)?;
        Ok(timeline.changes)
    }
}
