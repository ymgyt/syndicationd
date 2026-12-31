mod pagination;
mod sort;

pub(crate) use pagination::ConnectionIteratorExt;
pub use pagination::{Connection, Pagination};
pub use sort::{Sort, SortDirection};

pub(crate) use crate::timeline::query::TimelineChangeIteratorExt;

pub use crate::{
    feed::query::{FeedEntries, FeedEntriesCondition, FeedEntriesQuery},
    subscription::query::{
        SubscriptionCursor, SubscriptionCursorError, SubscriptionSortKey, Subscriptions,
        SubscriptionsQuery,
    },
    timeline::query::{
        EntryCursor, EntryCursorError, EntrySortKey, TimelineChange, TimelineChangesPage,
        TimelineChangesQuery, TimelineCursor, TimelineEntries, TimelineEntriesCondition,
        TimelineEntriesQuery, TimelineSortKey, Timelines, TimelinesQuery,
    },
};

/// A page request for a list with an explicit order and query-specific conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Query<S, C, Cond = ()> {
    pub sort: Sort<S>,
    pub pagination: Pagination<C>,
    pub condition: Cond,
}
