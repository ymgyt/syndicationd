use schemars::JsonSchema;
use serde::Deserialize;

use crate::error::ToolError;

#[derive(Deserialize, JsonSchema)]
pub(super) struct Pagination {
    /// Pass `pageInfo.endCursor` from the previous response when `pageInfo.hasNextPage` is true.
    after: Option<String>,
    /// Maximum number of items to return. Defaults to 20.
    #[schemars(range(min = 1, max = 100))]
    first: Option<i64>,
}

impl Pagination {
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
