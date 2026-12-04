use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};

use super::{
    Transaction,
    model::{Blob, db_timestamp},
};
use crate::{
    RegistryDbError, RegistryDbResult,
    crawl::blob::BlobRef,
    sqlite::compression::{CompressionAlgo, CompressionCodec, DefaultCompressionCodec},
};

impl Transaction<'_> {
    pub(crate) async fn put_blob(
        &mut self,
        bytes: &[u8],
        created_at: DateTime<Utc>,
    ) -> RegistryDbResult<BlobRef> {
        let digest = Sha256::digest(bytes).to_vec();
        if let Some(pk) = Blob::filter_by_digest(&digest)
            .select(Blob::fields().pk())
            .first()
            .exec(&mut self.inner)
            .await?
        {
            return Ok(BlobRef::new(pk));
        }

        let algo = CompressionAlgo::Zstd;
        let compressed = DefaultCompressionCodec
            .compress(algo, bytes)
            .map_err(RegistryDbError::permanent)?;
        let blob = Blob::create()
            .digest(digest)
            .compression_algo(algo.as_str())
            .uncompressed_len(i64::try_from(bytes.len()).map_err(RegistryDbError::permanent)?)
            .bytes(compressed)
            .created_at(db_timestamp(created_at)?)
            .exec(&mut self.inner)
            .await?;
        Ok(BlobRef::new(blob.pk))
    }
}
