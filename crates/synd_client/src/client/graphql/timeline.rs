use domain::timeline::{CelSrc, Filter, Timeline, TimelineAttrs, TimelineId, TimelineName};
use serde::{Deserialize, Deserializer};
use tracing::instrument;

use super::{Gql, GraphqlRequest};
use crate::{
    Client, SyndApiError,
    payload::{
        Connection, CreateTimelineInput, CreateTimelinePayload, TimelineChangesPayload,
        TimelineEntriesRequest, TimelineEntryConnection,
    },
};

const TIMELINE_CHANGES_QUERY: &str = graphql!(
    operation: "timeline_changes",
    fragments: ["timeline_entry", "entry", "link"],
);
const TIMELINE_ENTRIES_QUERY: &str = graphql!(
    operation: "timeline_entries",
    fragments: ["timeline_entries_page", "timeline_entry", "entry", "link"],
);
const TIMELINE_ENTRIES_IN_RANGE_QUERY: &str = graphql!(
    operation: "timeline_entries_in_range",
    fragments: ["timeline_entries_page", "timeline_entry", "entry", "link"],
);
const LIST_TIMELINES_QUERY: &str = graphql!(operation: "list_timelines");
const CREATE_TIMELINE_MUTATION: &str = graphql!(operation: "create_timeline");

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
    timelines: Connection<Gql<Timeline>>,
}

impl<'de> Deserialize<'de> for Gql<Timeline> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Fields {
            id: TimelineId,
            name: TimelineName,
            filter_expression: CelSrc,
            last_seq: i64,
        }

        let fields = Fields::deserialize(deserializer)?;
        let attrs = TimelineAttrs {
            name: fields.name,
            // The registry validates the expression before saving the timeline.
            filter: Filter::new_unchecked(fields.filter_expression),
        };
        Ok(Gql(Timeline::new_unchecked(
            fields.id,
            attrs,
            fields.last_seq,
        )))
    }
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
                .await?;
            let page = data.feed_registry.timelines;
            timelines.extend(page.nodes.into_iter().map(|Gql(timeline)| timeline));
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
    ) -> Result<CreateTimelinePayload, SyndApiError> {
        let data: CreateTimelineData = self
            .execute_graphql(&GraphqlRequest::new(
                CREATE_TIMELINE_MUTATION,
                CreateTimelineVariables { input },
            ))
            .await?;
        Ok(data.create_timeline)
    }

    #[instrument(skip(self))]
    pub async fn fetch_timeline_entries(
        &self,
        request: TimelineEntriesRequest,
    ) -> Result<TimelineEntryConnection, SyndApiError> {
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
    pub async fn fetch_timeline_changes(
        &self,
        timeline_id: TimelineId,
        since: i64,
        first: i64,
    ) -> Result<TimelineChangesPayload, SyndApiError> {
        let data: TimelineQueryData<TimelineChanges> = self
            .execute_graphql(&GraphqlRequest::new(
                TIMELINE_CHANGES_QUERY,
                TimelineChangesVariables {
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
