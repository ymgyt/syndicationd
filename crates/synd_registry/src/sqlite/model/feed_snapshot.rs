use synd_feed::types::FeedMeta;
use toasty::{Deferred, Json, Model};

use super::{Feed, FeedId};

/// The latest accepted feed metadata and the source body it came from.
#[derive(Debug, Model)]
#[table = "feed_snapshot"]
pub(crate) struct FeedSnapshot {
    #[key]
    feed_id: FeedId,
    #[belongs_to(key = feed_id, references = id)]
    feed: Deferred<Feed>,
    #[column("meta_json", type = text)]
    pub(super) meta: Json<FeedMeta>,
    body_blob_pk: i64,
}
