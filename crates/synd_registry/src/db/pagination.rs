use toasty::stmt::{IntoExpr, List, Path, Query};

use crate::query::{Pagination, SortDirection};

pub(super) trait PageSizeExt {
    fn with_lookahead(self) -> usize;
}

impl PageSizeExt for usize {
    fn with_lookahead(self) -> usize {
        self.saturating_add(1)
            .min(usize::try_from(i64::MAX).unwrap_or(usize::MAX))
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
