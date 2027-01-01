use async_graphql::{ID, Scalar, ScalarType, Value};
use domain::{feed::FeedUrl, subscription::SubscriptionId, timeline::TimelineName};
use jiff::Timestamp;

use super::{
    adaptor::Gql,
    error::{invalid_input, invalid_scalar},
};

pub(super) fn parse_subscription_id(id: &ID) -> async_graphql::Result<SubscriptionId> {
    id.parse()
        .map_err(|_| invalid_input("Invalid subscription ID"))
}

#[Scalar(name = "FeedUrl")]
impl ScalarType for Gql<FeedUrl> {
    fn parse(value: Value) -> async_graphql::InputValueResult<Self> {
        let Value::String(value) = value else {
            return Err(invalid_scalar("Expected a string"));
        };
        value
            .parse()
            .map(Gql)
            .map_err(|_| invalid_scalar("Invalid feed URL"))
    }

    fn to_value(&self) -> Value {
        Value::String(self.0.to_string())
    }
}

#[Scalar(name = "Time")]
impl ScalarType for Gql<Timestamp> {
    fn parse(value: async_graphql::Value) -> async_graphql::InputValueResult<Self> {
        let Value::String(value) = value else {
            return Err(invalid_scalar("Expected a string"));
        };

        value
            .parse()
            .map(Gql)
            .map_err(|_| invalid_scalar("Invalid timestamp"))
    }

    fn to_value(&self) -> async_graphql::Value {
        Value::String(self.0.to_string())
    }
}

#[Scalar(name = "TimelineName")]
impl ScalarType for Gql<TimelineName> {
    fn parse(value: Value) -> async_graphql::InputValueResult<Self> {
        match value {
            Value::String(name) => Ok(Gql(name.into())),
            _ => Err(invalid_scalar("Expected a string")),
        }
    }

    fn to_value(&self) -> Value {
        Value::String(self.0.as_str().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_feed_url() {
        assert!(Gql::<FeedUrl>::parse(Value::Null).is_err());
        assert!(Gql::<FeedUrl>::parse(Value::String("file:///feed".into())).is_err());
        let value = Value::String("https://example.org/rss".into());
        assert!(Gql::<FeedUrl>::parse(value.clone()).is_ok_and(|url| url.to_value() == value));
    }

    #[test]
    fn parse_rfc3339_time() {
        assert!(Gql::<Timestamp>::parse(async_graphql::Value::Null).is_err());
        assert!(
            Gql::<Timestamp>::parse(async_graphql::Value::String("2024-06-09T01:02:03Z".into()))
                .is_ok()
        );
    }
}
