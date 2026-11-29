use toasty::Embed;

use super::AsDb;

#[derive(Debug, Clone, PartialEq, Eq, Embed)]
pub(crate) struct SubscriberId(String);

impl AsDb for crate::SubscriberId {
    type Db = SubscriberId;

    fn as_db(&self) -> SubscriberId {
        SubscriberId(self.as_str().to_owned())
    }
}
