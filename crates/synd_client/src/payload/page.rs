use serde::{Deserialize, Serialize};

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
    pub(crate) fn advances_from(&self, after: Option<&str>) -> bool {
        !self.has_next_page
            || self
                .end_cursor
                .as_deref()
                .is_some_and(|cursor| Some(cursor) != after)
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
