use serde::Serialize;

/// Ordering requested by the caller for a query-specific key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Sort<K> {
    pub(crate) key: K,
    pub(crate) direction: SortDirection,
}

impl<K> Sort<K> {
    pub fn new(key: K, direction: SortDirection) -> Self {
        Self { key, direction }
    }
}

/// Direction in which to traverse the sort key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SortDirection {
    Asc,
    Desc,
}
