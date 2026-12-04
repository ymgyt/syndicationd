use sqlx::{Sqlite, Transaction};

use super::{
    compression::{
        CompressionAlgo, CompressionCodec, DefaultCompressionCodec, StoredCompressedBytes,
    },
    error::{DecodeResultExt, IntoDbResult, SqliteError, SqliteResult},
};
use crate::{RegistryDbResult, crawl::blob::BlobRef, db::BlobDb};

async fn find<C>(
    tx: &mut Transaction<'_, Sqlite>,
    compression: C,
    blob: BlobRef,
) -> SqliteResult<Vec<u8>>
where
    C: CompressionCodec,
{
    let row = sqlx::query_as::<_, BlobRow>(
        r#"
            SELECT
                compression_algo,
                uncompressed_len,
                bytes
            FROM blob
            WHERE pk = ?
            "#,
    )
    .bind(blob.pk())
    .fetch_optional(&mut **tx)
    .await?;

    let Some(row) = row else {
        return Err(SqliteError::not_found("blob", blob.pk().to_string()));
    };
    let algo = row.compression_algo.parse::<CompressionAlgo>().decode()?;
    let uncompressed_len = to_usize(row.uncompressed_len, "uncompressed blob length")?;

    Ok(compression.decompress(
        algo,
        StoredCompressedBytes {
            bytes: row.bytes.as_slice(),
            uncompressed_len,
        },
    )?)
}

#[derive(sqlx::FromRow)]
struct BlobRow {
    compression_algo: String,
    uncompressed_len: i64,
    bytes: Vec<u8>,
}

fn to_usize(value: i64, field: &'static str) -> SqliteResult<usize> {
    usize::try_from(value)
        .map_err(|_| SqliteError::decode_message(format!("{field} must be non-negative")))
}

impl BlobDb for super::SqliteRegistryTx<'_> {
    async fn find_blob(&mut self, blob: BlobRef) -> RegistryDbResult<Vec<u8>> {
        find(&mut self.tx, DefaultCompressionCodec, blob).await.db()
    }
}
