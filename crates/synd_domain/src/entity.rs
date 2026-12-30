/// The resulting entity and whether its state changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update<T> {
    Changed(T),
    Unchanged(T),
}
