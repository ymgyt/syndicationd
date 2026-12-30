use jiff::Timestamp;
use toasty::Model;

/// Compressed feed body identified by the SHA-256 digest of its original bytes.
#[derive(Debug, Model)]
#[table = "blob"]
pub(crate) struct Blob {
    #[key]
    #[auto]
    pub(crate) pk: i64,
    #[unique]
    digest: Vec<u8>,
    compression_algo: String,
    uncompressed_len: i64,
    bytes: Vec<u8>,
    created_at: Timestamp,
}
