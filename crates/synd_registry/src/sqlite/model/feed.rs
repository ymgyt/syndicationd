use synd_domain::feed::{FeedInner, FeedUrl};
use toasty::{Deferred, Json, Model, schema::QueryMany, stmt::in_list};
use uuid::Uuid;

use super::{AsDb, CrawlTarget, Entry, FeedEntry, Subscription};
use crate::{
    feed,
    query::{EntrySortKey, FeedEntriesQuery, SortDirection},
    sqlite::pagination::{PageSizeExt, after_entry},
};

/// Toasty panics on range comparisons of embedded UUIDs in SQLite.
pub(crate) type FeedId = Uuid;

impl AsDb for feed::FeedId {
    type Db = FeedId;

    fn as_db(&self) -> FeedId {
        self.as_uuid()
    }
}

/// A registered feed, its latest parsed fields and the body they came from.
#[derive(Debug, Model)]
#[table = "feed"]
pub(crate) struct Feed {
    #[key]
    pub(crate) id: FeedId,
    #[unique]
    pub(crate) url: String,
    #[column("inner_json", type = text)]
    inner: Json<FeedInner>,
    body_blob_pk: i64,
    #[has_one]
    pub(crate) subscription: Deferred<Option<Subscription>>,
    #[has_one]
    pub(crate) target: Deferred<Option<CrawlTarget>>,
    #[has_many]
    memberships: Deferred<Vec<FeedEntry>>,
    #[has_many(via = memberships.entry)]
    current_entries: Deferred<Vec<Entry>>,
}

impl Feed {
    pub(crate) fn for_ids(ids: &[feed::FeedId]) -> QueryMany<Self> {
        let ids = ids.iter().map(AsDb::as_db).collect::<Vec<_>>();
        Self::filter(in_list(Self::fields().id(), ids))
    }

    pub(crate) fn for_urls(urls: &[FeedUrl]) -> QueryMany<Self> {
        let urls = urls.iter().map(FeedUrl::as_str).collect::<Vec<_>>();
        Self::filter(in_list(Self::fields().url(), urls))
    }

    pub(crate) fn entries_for(query: &FeedEntriesQuery) -> QueryMany<Entry> {
        let fields = Entry::fields();
        let mut rows = Self::filter_by_id(query.condition.feed_id.as_db()).current_entries();
        let EntrySortKey::OrderTime = query.sort.key;
        if let Some(cursor) = &query.pagination.after {
            rows = rows.filter(after_entry(
                fields.order_time(),
                fields.id(),
                cursor,
                query.sort.direction,
            ));
        }
        match query.sort.direction {
            SortDirection::Asc => rows
                .order_by(fields.order_time().asc())
                .order_by(fields.id().asc()),
            SortDirection::Desc => rows
                .order_by(fields.order_time().desc())
                .order_by(fields.id().desc()),
        }
        .limit(query.pagination.first.get().with_lookahead())
    }
}

impl From<Feed> for feed::Feed {
    fn from(row: Feed) -> Self {
        let feed = Self::new(row.id.into(), row.inner.0);
        debug_assert_eq!(feed.url().as_str(), row.url);
        feed
    }
}
