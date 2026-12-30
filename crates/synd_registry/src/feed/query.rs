use synd_domain::feed::entry::Entry;

use crate::RegistryDbResult;

/// The first entries in a feed's latest snapshot, in display order.
#[derive(Debug, Clone, Default)]
pub struct FeedEntriesPage {
    pub entries: Vec<Entry>,
    pub has_next_page: bool,
}

impl FeedEntriesPage {
    pub(crate) fn from_rows(
        rows: impl ExactSizeIterator<Item = RegistryDbResult<Entry>>,
        first: usize,
    ) -> RegistryDbResult<Self> {
        Ok(Self {
            has_next_page: rows.len() > first,
            entries: rows.take(first).collect::<Result<_, _>>()?,
        })
    }
}
