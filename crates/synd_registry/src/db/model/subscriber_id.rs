use toasty::Embed;

use super::AsDb;

#[derive(Debug, Clone, PartialEq, Eq, Embed)]
pub(crate) struct SubscriberId(String);

impl From<SubscriberId> for crate::SubscriberId {
    fn from(id: SubscriberId) -> Self {
        Self::new(id.0)
    }
}

impl AsDb for crate::SubscriberId {
    type Db = SubscriberId;

    fn as_db(&self) -> SubscriberId {
        SubscriberId(self.as_str().to_owned())
    }
}
