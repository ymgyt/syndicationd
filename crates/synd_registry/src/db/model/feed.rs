use toasty::{Deferred, Embed, Model};

use super::{FeedSubscription, FeedUrl};

/// Internal feed identity shared by the feed row and its foreign keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Embed)]
pub(crate) struct FeedPk(i64);

/// A registered feed endpoint, including feeds that have never been crawled.
#[derive(Debug, Model)]
#[table = "feed"]
pub(crate) struct Feed {
    #[key]
    #[auto]
    pub(crate) pk: FeedPk,
    #[unique]
    pub(crate) url: FeedUrl,
    #[has_many]
    pub(crate) subscriptions: Deferred<Vec<FeedSubscription>>,
}
