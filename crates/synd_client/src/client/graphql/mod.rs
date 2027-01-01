use graphql_client::Response;
use o11y::opentelemetry::extension::OpenTelemetrySpanExt as _;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use tracing::{Span, debug};

use super::Client;
use crate::SyndApiError;

macro_rules! graphql {
    (operation: $operation:literal $(,)?) => {
        include_str!(concat!("query/", $operation, ".gql"))
    };
    (operation: $operation:literal, fragments: [$($fragment:literal),+ $(,)?] $(,)?) => {
        concat!(
            graphql!(operation: $operation),
            $(include_str!(concat!("fragment/", $fragment, ".gql")),)+
        )
    };
}

mod feed;
mod timeline;

const GRAPHQL_PATH: &str = "/graphql";

/// Decodes GraphQL fields into a domain value.
#[derive(Debug)]
struct Gql<T>(T);

#[derive(Debug, Serialize)]
pub(super) struct GraphqlRequest<V> {
    query: &'static str,
    variables: V,
}

impl<V> GraphqlRequest<V> {
    pub(super) fn new(query: &'static str, variables: V) -> Self {
        Self { query, variables }
    }
}

fn decode_response<T: DeserializeOwned>(
    response: Response<Box<RawValue>>,
) -> Result<T, SyndApiError> {
    let errors = response.errors.unwrap_or_default();
    if !errors.is_empty() {
        return Err(SyndApiError::Graphql { errors });
    }
    let data = response.data.ok_or(SyndApiError::UnexpectedResponse {
        context: "response does not contain data and errors",
    })?;
    Ok(serde_json::from_str(data.get())?)
}

impl Client {
    pub(super) async fn execute_graphql<Variables, ResponseData>(
        &self,
        request: &GraphqlRequest<Variables>,
    ) -> Result<ResponseData, SyndApiError>
    where
        Variables: Serialize,
        ResponseData: DeserializeOwned,
    {
        let mut request = self
            .client
            .post(self.endpoint.join(GRAPHQL_PATH)?)
            .json(request)
            .build()
            .map_err(SyndApiError::BuildRequest)?;

        o11y::opentelemetry::http::inject_with_baggage(
            &Span::current().context(),
            request.headers_mut(),
            std::iter::once(o11y::request_id_key_value()),
        );

        debug!(url = request.url().as_str(), "Send request");

        let response: Response<Box<RawValue>> = self
            .client
            .execute(request)
            .await
            .map_err(SyndApiError::from_send_error)?
            .error_for_status()
            .map_err(SyndApiError::from_status_error)?
            .json()
            .await
            .map_err(SyndApiError::DecodeResponse)?;

        decode_response(response)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use graphql_client::Response;

    use super::{SyndApiError, decode_response};

    #[test]
    fn partial_response_returns_graphql_errors() {
        let response = serde_json::from_str::<Response<_>>(
            r#"{"data":{"count":7},"errors":[{"message":"field failed"}]}"#,
        )
        .unwrap();
        assert!(matches!(
            decode_response::<HashMap<String, u32>>(response),
            Err(SyndApiError::Graphql { errors }) if errors[0].message == "field failed"
        ));
    }

    #[test]
    fn malformed_data_without_graphql_errors_is_a_decode_error() {
        let response = serde_json::from_str::<Response<_>>(r#"{"data":{"count":null}}"#).unwrap();
        assert!(matches!(
            decode_response::<HashMap<String, u32>>(response),
            Err(SyndApiError::Json(_))
        ));
    }
}
