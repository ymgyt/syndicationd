use serde::{Deserialize, Serialize};

use crate::SyndApiError;

/// Cursor and page size for a single page of results.
#[derive(Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
pub struct Pagination {
    /// Pass `pageInfo.endCursor` from the previous response when `pageInfo.hasNextPage` is true.
    after: Option<String>,
    /// Requested page size. Defaults to 20. The server returns at most 100 items per page.
    #[cfg_attr(feature = "jsonschema", schemars(range(min = 1)))]
    first: Option<i64>,
}

impl Pagination {
    /// Requests up to `count` items from the start of the collection.
    pub fn first(count: i64) -> Self {
        Self::new(None, Some(count))
    }

    /// Omit the cursor to start at the first page and the size to use the server default.
    pub fn new(after: Option<String>, first: Option<i64>) -> Self {
        Self { after, first }
    }
}

/// One page of nodes and the cursor state returned by GraphQL.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Connection<T> {
    pub nodes: Vec<T>,
    pub page_info: PageInfo,
}

impl<T> Connection<T> {
    /// Maps each node in order while preserving the page's cursor information.
    pub fn map<U>(self, f: impl FnMut(T) -> U) -> Connection<U> {
        Connection {
            nodes: self.nodes.into_iter().map(f).collect(),
            page_info: self.page_info,
        }
    }
}

/// Cursor information for a GraphQL connection.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "jsonschema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub has_next_page: bool,
    pub end_cursor: Option<String>,
}

impl PageInfo {
    /// Updates `after` for the next request. Returns false if there is no next cursor.
    /// Returns an error if the server repeats the request cursor.
    pub fn advance_cursor(&self, after: &mut Option<String>) -> Result<bool, SyndApiError> {
        let Some(next) = self.next_cursor() else {
            return Ok(false);
        };
        if after.as_deref() == Some(next) {
            return Err(SyndApiError::UnexpectedResponse {
                context: "pagination cursor did not advance",
            });
        }
        *after = Some(next.to_owned());
        Ok(true)
    }

    /// Returns the cursor to pass as `after` when another page is available.
    pub fn next_cursor(&self) -> Option<&str> {
        if self.has_next_page {
            self.end_cursor.as_deref()
        } else {
            None
        }
    }
}
