/// The outcome of updating an entity, with details only when it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update<T> {
    Changed(T),
    Unchanged,
}
