use serde::{Deserialize, Serialize};

/// Database reference to one stored byte blob.
///
/// Serializes as the raw pk so journal events can carry blob references.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BlobRef {
    pk: i64,
}

impl BlobRef {
    pub fn new(pk: i64) -> Self {
        Self { pk }
    }

    pub fn pk(self) -> i64 {
        self.pk
    }
}
