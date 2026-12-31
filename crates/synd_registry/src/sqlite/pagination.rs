use jiff::Timestamp;
use toasty::stmt::{Expr, IntoExpr, List, Path, Query};

use crate::query::{EntryCursor, Pagination, SortDirection};

pub(super) trait PageSizeExt {
    fn with_lookahead(self) -> usize;
}

impl PageSizeExt for usize {
    fn with_lookahead(self) -> usize {
        self.saturating_add(1)
            .min(usize::try_from(i64::MAX).unwrap_or(usize::MAX))
    }
}

/// Both feed and timeline entries use the same `(order_time, entry_id)` order.
pub(super) fn after_entry<M>(
    order_time: Path<M, Timestamp>,
    entry_id: Path<M, String>,
    cursor: &EntryCursor,
    direction: SortDirection,
) -> Expr<bool> {
    let time = cursor.order_time();
    let id = cursor.entry_id().to_string();
    // Keep an index bound while avoiding Toasty's tuple comparison with a timestamp.
    let same_time = order_time.clone().eq(time);
    match direction {
        SortDirection::Asc => order_time
            .clone()
            .ge(time)
            .and(order_time.gt(time).or(same_time.and(entry_id.gt(id)))),
        SortDirection::Desc => order_time
            .clone()
            .le(time)
            .and(order_time.lt(time).or(same_time.and(entry_id.lt(id)))),
    }
}

/// Page by a non-null sort key and a unique ID in the same direction.
pub(super) fn page_by<M, K, I, C>(
    mut rows: Query<List<M>>,
    (key, id): (Path<M, K>, Path<M, I>),
    direction: SortDirection,
    pagination: &Pagination<C>,
    position: impl FnOnce(&C) -> (K, I),
) -> Query<List<M>>
where
    K: Clone + IntoExpr<K>,
    I: IntoExpr<I>,
{
    if let Some(cursor) = &pagination.after {
        let (value, last_id) = position(cursor);
        // Keep the leading range explicit so SQLite can seek into a composite index.
        let different_key = key.clone().ne(value.clone());
        rows = rows.filter(match direction {
            SortDirection::Asc => key
                .clone()
                .ge(value)
                .and(different_key.or(id.clone().gt(last_id))),
            SortDirection::Desc => key
                .clone()
                .le(value)
                .and(different_key.or(id.clone().lt(last_id))),
        });
    }
    rows.set_order_by(match direction {
        SortDirection::Asc => (key.asc(), id.asc()),
        SortDirection::Desc => (key.desc(), id.desc()),
    });
    rows.limit(pagination.first.get().with_lookahead())
}
