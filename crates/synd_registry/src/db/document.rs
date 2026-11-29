use std::fmt::Display;

/// A relational key and its copy in a stored JSON document disagree.
#[derive(Debug, thiserror::Error)]
#[error("stored {field} mismatch: relational={relational}, document={document}")]
pub(crate) struct DocumentKeyMismatch {
    field: &'static str,
    relational: String,
    document: String,
}

pub(crate) fn verify_document_key<T: Eq + Display>(
    field: &'static str,
    relational: &T,
    document: &T,
) -> Result<(), DocumentKeyMismatch> {
    if relational == document {
        return Ok(());
    }
    Err(DocumentKeyMismatch {
        field,
        relational: relational.to_string(),
        document: document.to_string(),
    })
}
