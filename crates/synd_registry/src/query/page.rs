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

    fn collect_validated_page<C>(
        mut self,
        first: usize,
        cursor: impl FnOnce(&T) -> C,
    ) -> Result<Page<T, C>, E> {
        let page = self.by_ref().collect_page(first, cursor)?;
        // Validate the lookahead row before returning a cursor that leads to it.
        self.try_for_each(|row| row.map(drop))?;
        Ok(page)
    }
}

impl<I, T, E> PageIteratorExt<T, E> for I where I: ExactSizeIterator<Item = Result<T, E>> {}

#[cfg(test)]
mod tests {
    use super::PageIteratorExt;

    #[test]
    fn validated_pages_report_lookahead_errors() {
        let rows = [Ok(10), Err("invalid lookahead")];
        let page = rows.into_iter().collect_page(1, |id| *id).unwrap();
        assert_eq!(page.nodes, [10]);
        assert_eq!(page.end_cursor, Some(10));
        assert!(page.has_next_page);
        assert_eq!(
            rows.into_iter()
                .collect_validated_page(1, |id| *id)
                .unwrap_err(),
            "invalid lookahead"
        );
    }
}
