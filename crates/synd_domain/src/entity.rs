/// The outcome of updating an entity, with details only when it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update<T> {
    Changed(T),
    Unchanged,
}

/// A single field in a partial update. Set(None) clears a nullable field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FieldPatch<T> {
    #[default]
    Keep,
    Set(T),
}

impl<T: PartialEq> FieldPatch<T> {
    pub(crate) fn apply_to(self, field: &mut T) -> bool {
        match self {
            Self::Set(value) if value != *field => {
                *field = value;
                true
            }
            _ => false,
        }
    }
}
