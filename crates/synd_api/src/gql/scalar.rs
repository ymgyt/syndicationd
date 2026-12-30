use async_graphql::{InputValueError, Scalar, ScalarType, Value};
use chrono::Utc;
use synd_feed::types::Time;

use super::adaptor::Gql;

#[Scalar(name = "Rfc3339Time")]
impl ScalarType for Gql<Time> {
    fn parse(value: async_graphql::Value) -> async_graphql::InputValueResult<Self> {
        let Value::String(value) = value else {
            return Err(InputValueError::expected_type(value));
        };

        chrono::DateTime::parse_from_rfc3339(&value)
            .map(|t| t.with_timezone(&Utc))
            .map(Gql)
            .map_err(InputValueError::custom)
    }

    fn to_value(&self) -> async_graphql::Value {
        async_graphql::Value::String(self.0.to_rfc3339())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rfc3339_time() {
        assert!(Gql::<Time>::parse(async_graphql::Value::Null).is_err());
        assert!(
            Gql::<Time>::parse(async_graphql::Value::String("2024-06-09T01:02:03Z".into())).is_ok()
        );
    }
}
