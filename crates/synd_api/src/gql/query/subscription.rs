use async_graphql::{Enum, InputObject};
use synd_registry::query::Sort;

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
#[graphql(remote = "synd_registry::query::SortDirection")]
enum SortDirection {
    Asc,
    Desc,
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
#[graphql(remote = "synd_registry::query::SubscriptionSortKey")]
enum SubscriptionSortKey {
    SubscribedAt,
}

#[derive(InputObject)]
pub(super) struct SubscriptionSortInput {
    key: SubscriptionSortKey,
    direction: SortDirection,
}

impl From<SubscriptionSortInput> for Sort<synd_registry::query::SubscriptionSortKey> {
    fn from(input: SubscriptionSortInput) -> Self {
        Self {
            key: input.key.into(),
            direction: input.direction.into(),
        }
    }
}
