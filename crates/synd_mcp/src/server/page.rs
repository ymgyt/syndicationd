use client::payload::{Connection, PageInfo};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::ToolError;

#[derive(Deserialize, JsonSchema)]
pub(super) struct PageParams {
    /// Cursor returned as `next_cursor` by the previous page of this tool.
    after: Option<String>,
    /// Maximum number of items to return. Defaults to 20.
    #[schemars(range(min = 1, max = 100))]
    first: Option<i64>,
}

impl PageParams {
    pub(super) fn first(&self) -> Result<i64, ToolError> {
        match self.first.unwrap_or(20) {
            first @ 1..=100 => Ok(first),
            _ => Err(ToolError::InvalidPageSize),
        }
    }

    pub(super) fn into_after(self) -> Option<String> {
        self.after
    }
}

#[derive(Serialize, JsonSchema)]
pub(super) struct Page<T> {
    items: Vec<T>,
    /// Pass this as `after` to fetch the next page. Null on the last page.
    next_cursor: Option<String>,
}

impl<N, T: From<N>> From<Connection<N>> for Page<T> {
    fn from(connection: Connection<N>) -> Self {
        Self::from_connection(connection, T::from)
    }
}

impl<T> Page<T> {
    pub(super) fn from_connection<N>(connection: Connection<N>, map: impl FnMut(N) -> T) -> Self {
        let next_cursor = match connection.page_info {
            PageInfo::Complete { .. } => None,
            PageInfo::More { next_cursor } => Some(next_cursor),
        };
        Self {
            items: connection.nodes.into_iter().map(map).collect(),
            next_cursor,
        }
    }
}
