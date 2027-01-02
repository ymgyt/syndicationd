use std::num::NonZeroUsize;

/// Exclusive cursor and maximum number of nodes to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pagination<C> {
    pub(crate) after: Option<C>,
    pub(crate) first: NonZeroUsize,
}

impl<C> Pagination<C> {
    pub fn new(after: Option<C>, first: NonZeroUsize) -> Self {
        Self { after, first }
    }
}

/// A page of nodes in cursor order.
#[derive(Debug, Clone)]
pub struct Connection<T> {
    pub nodes: Vec<T>,
    pub has_next_page: bool,
}

impl<T> Default for Connection<T> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            has_next_page: false,
        }
    }
}

pub(crate) trait ConnectionIteratorExt<T, E>:
    ExactSizeIterator<Item = Result<T, E>> + Sized
{
    fn collect_connection(self, first: NonZeroUsize) -> Result<Connection<T>, E> {
        let has_next_page = self.len() > first.get();
        let nodes = self.take(first.get()).collect::<Result<Vec<_>, _>>()?;
        Ok(Connection {
            nodes,
            has_next_page,
        })
    }
}

impl<I, T, E> ConnectionIteratorExt<T, E> for I where I: ExactSizeIterator<Item = Result<T, E>> {}

#[cfg(test)]
mod tests {
    use super::{ConnectionIteratorExt, NonZeroUsize};

    #[test]
    fn lookahead_error_is_reported_on_the_next_page() {
        let mut rows = [Ok(10), Err("invalid entry")].into_iter();
        let page = rows.by_ref().collect_connection(NonZeroUsize::MIN).unwrap();
        assert_eq!(page.nodes, [10]);
        assert!(page.has_next_page);
        assert_eq!(
            rows.collect_connection(NonZeroUsize::MIN).unwrap_err(),
            "invalid entry"
        );
    }
}
