/// Adapts a domain value to a GraphQL object.
#[derive(Clone)]
pub(super) struct Gql<T>(pub(super) T);
