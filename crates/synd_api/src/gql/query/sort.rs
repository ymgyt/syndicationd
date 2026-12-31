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

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
#[graphql(remote = "synd_registry::query::EntrySortKey")]
enum EntrySortKey {
    OrderTime,
}

#[derive(InputObject)]
pub(in crate::gql) struct EntrySortInput {
    key: EntrySortKey,
    direction: SortDirection,
}

impl From<EntrySortInput> for Sort<synd_registry::query::EntrySortKey> {
    fn from(input: EntrySortInput) -> Self {
        Self {
            key: input.key.into(),
            direction: input.direction.into(),
        }
    }
}

#[derive(Enum, Clone, Copy, PartialEq, Eq)]
#[graphql(remote = "synd_registry::query::TimelineSortKey")]
enum TimelineSortKey {
    Name,
}

#[derive(InputObject)]
pub(super) struct TimelineSortInput {
    key: TimelineSortKey,
    direction: SortDirection,
}

impl From<TimelineSortInput> for Sort<synd_registry::query::TimelineSortKey> {
    fn from(input: TimelineSortInput) -> Self {
        Self {
            key: input.key.into(),
            direction: input.direction.into(),
        }
    }
}
