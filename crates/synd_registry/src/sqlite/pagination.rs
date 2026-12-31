use jiff::Timestamp;
use toasty::stmt::{Expr, Path};

use crate::query::{EntryCursor, SortDirection};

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
