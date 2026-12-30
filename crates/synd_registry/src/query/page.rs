use super::Sort;

/// Ordering, exclusive cursor, and maximum number of nodes to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pagination<K, C> {
    pub sort: Sort<K>,
    pub after: Option<C>,
    pub first: usize,
}

/// A page of nodes in cursor order.
#[derive(Debug, Clone)]
pub struct Page<T, C> {
    pub nodes: Vec<T>,
    pub has_next_page: bool,
    pub end_cursor: Option<C>,
}

impl<T, C> Default for Page<T, C> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            has_next_page: false,
            end_cursor: None,
        }
    }
}

pub(crate) trait PageIteratorExt<T, E>:
    ExactSizeIterator<Item = Result<T, E>> + Sized
{
    fn collect_page<C>(self, first: usize, cursor: impl FnOnce(&T) -> C) -> Result<Page<T, C>, E> {
        let has_next_page = self.len() > first;
        let nodes = self.take(first).collect::<Result<Vec<_>, _>>()?;
        let end_cursor = nodes.last().map(cursor);
        Ok(Page {
            nodes,
            has_next_page,
            end_cursor,
        })
    }
}

impl<I, T, E> PageIteratorExt<T, E> for I where I: ExactSizeIterator<Item = Result<T, E>> {}

#[cfg(test)]
mod tests {
    use super::PageIteratorExt;

    #[test]
    fn lookahead_error_is_reported_on_the_next_page() {
        let mut rows = [Ok(10), Err("invalid entry")].into_iter();
        let page = rows.by_ref().collect_page(1, |id| *id).unwrap();
        assert_eq!(page.nodes, [10]);
        assert_eq!(page.end_cursor, Some(10));
        assert!(page.has_next_page);
        assert_eq!(rows.collect_page(1, |id| *id).unwrap_err(), "invalid entry");
    }
}
