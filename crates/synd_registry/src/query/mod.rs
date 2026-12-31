mod page;
mod sort;

pub(crate) use page::ConnectionIteratorExt;
pub use page::{Connection, Pagination};
pub use sort::{Sort, SortDirection};

pub(crate) use crate::timeline::query::TimelineChangeIteratorExt;

pub use crate::{
    feed::query::{FeedEntriesCondition, FeedEntriesPage, FeedEntriesQuery},
    subscription::query::{
        SubscriptionCursor, SubscriptionCursorError, SubscriptionSortKey, Subscriptions,
        SubscriptionsQuery,
    },
    timeline::query::{
        EntryCursor, EntryCursorError, EntrySortKey, TimelineChange, TimelineChangesPage,
        TimelineChangesQuery, TimelineEntriesCondition, TimelineEntriesPage, TimelineEntriesQuery,
    },
};

/// A page request for a list with an explicit order and query-specific conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Query<S, C, Cond = ()> {
    pub sort: Sort<S>,
    pub pagination: Pagination<C>,
    pub condition: Cond,
}
