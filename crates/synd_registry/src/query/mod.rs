mod pagination;
mod sort;

pub(crate) use pagination::ConnectionIteratorExt;
pub use pagination::{Connection, Pagination};
pub use sort::{Sort, SortDirection};

pub(crate) use crate::timeline::query::TimelineEntryChangeIteratorExt;

pub use crate::{
    feed::query::{FeedEntries, FeedEntriesCondition, FeedEntriesQuery},
    subscription::query::{
        SubscriptionCursor, SubscriptionSortKey, Subscriptions, SubscriptionsCondition,
        SubscriptionsQuery,
    },
    timeline::query::{
        EntryCursor, EntrySortKey, TimelineCursor, TimelineEntries, TimelineEntriesCondition,
        TimelineEntriesQuery, TimelineEntryChange, TimelineEntryChangesPage,
        TimelineEntryChangesQuery, TimelineSortKey, Timelines, TimelinesQuery,
    },
};

/// A page request for a list with an explicit order and query-specific conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Query<S, C, Cond = ()> {
    pub sort: Sort<S>,
    pub pagination: Pagination<C>,
    pub condition: Cond,
}
