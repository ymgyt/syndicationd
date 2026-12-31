use synd_domain::feed::{FeedInner, FeedUrl};
use toasty::{
    Deferred, Json, Model,
    schema::QueryMany,
    stmt::{IntoStatement, List, Query, in_list},
};
use uuid::Uuid;

use super::{AsDb, CrawlTarget, Entry, FeedEntry, Subscription};
use crate::{
    feed,
    query::{EntrySortKey, FeedEntriesQuery},
    sqlite::pagination::page_by,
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

    pub(crate) fn entries_for(query: &FeedEntriesQuery) -> Query<List<Entry>> {
        let fields = Entry::fields();
        let rows = Self::filter_by_id(query.condition.feed_id.as_db())
            .current_entries()
            .into_statement()
            .into_query()
            .expect("current_entries produces a select query");
        let EntrySortKey::OrderTime = query.sort.key;
        page_by(
            rows,
            (fields.order_time(), fields.id()),
            query.sort.direction,
            &query.pagination,
            |cursor| (cursor.order_time(), cursor.entry_id().to_string()),
        )
    }
}

impl From<Feed> for feed::Feed {
    fn from(row: Feed) -> Self {
        let feed = Self::new(row.id.into(), row.inner.0);
        debug_assert_eq!(feed.url().as_str(), row.url);
        feed
    }
}
