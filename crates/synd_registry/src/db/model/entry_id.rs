use synd_feed::entry;
use toasty::Embed;

use super::AsDb;

#[derive(Debug, Clone, PartialEq, Eq, Embed)]
pub(crate) struct EntryId(String);

impl AsDb for entry::EntryId {
    type Db = EntryId;

    fn as_db(&self) -> EntryId {
        EntryId(self.as_str().to_owned())
    }
}

impl TryFrom<EntryId> for entry::EntryId {
    type Error = entry::EntryIdError;

    fn try_from(id: EntryId) -> Result<Self, Self::Error> {
        Self::parse(id.0)
    }
}
