use bon::Builder;

mod pagination;
mod sort;

pub(crate) use pagination::ConnectionIteratorExt;
pub use pagination::{Connection, Pagination};
pub use sort::{Sort, SortDirection};

pub(crate) use crate::timeline::query::TimelineEntryChangeIteratorExt;

pub use crate::{
    feed::query::{FeedEntriesCondition, FeedEntriesQuery},
    subscription::query::{
        SubscriptionCursor, SubscriptionSortKey, SubscriptionsCondition, SubscriptionsQuery,
    },
    timeline::query::{
        EntryCursor, EntrySortKey, TimelineCursor, TimelineEntriesCondition, TimelineEntriesQuery,
        TimelineEntryChange, TimelineEntryChangesPage, TimelineEntryChangesQuery, TimelineSortKey,
        TimelinesQuery,
    },
};

/// A page request for a list with an explicit order and query-specific conditions.
#[derive(Debug, Builder, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Query<S, C, Cond = ()> {
    pub(crate) sort: Sort<S>,
    pub(crate) pagination: Pagination<C>,
    pub(crate) condition: Cond,
}
