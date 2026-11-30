use std::fmt::Debug;

use graphql_client::Response;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use synd_support::o11y::opentelemetry::extension::OpenTelemetrySpanExt as _;
use tracing::{Span, debug, warn};

use super::Client;
use crate::SyndApiError;

mod feed;
mod timeline;

const GRAPHQL_PATH: &str = "/graphql";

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

pub(super) enum GraphqlOutcome<T> {
    Complete(T),
    Partial {
        data: T,
        errors: Vec<graphql_client::Error>,
    },
    Rejected {
        errors: Vec<graphql_client::Error>,
    },
    Empty,
}

/// GraphQL data accepted by an operation that permits partial results.
pub(super) enum AcceptedGraphqlData<T> {
    Complete(T),
    Partial {
        data: T,
        errors: Vec<graphql_client::Error>,
    },
}

impl<T> GraphqlOutcome<T> {
    pub(super) fn require_complete(self) -> Result<T, SyndApiError> {
        match self {
            Self::Complete(data) => Ok(data),
            Self::Partial { errors, .. } | Self::Rejected { errors } => {
                Err(SyndApiError::Graphql { errors })
            }
            Self::Empty => Err(SyndApiError::UnexpectedResponse {
                context: "response does not contain data and errors",
            }),
        }
    }

    pub(super) fn accept_partial(self) -> Result<AcceptedGraphqlData<T>, SyndApiError> {
        match self {
            Self::Complete(data) => Ok(AcceptedGraphqlData::Complete(data)),
            Self::Partial { data, errors } => Ok(AcceptedGraphqlData::Partial { data, errors }),
            Self::Rejected { errors } => Err(SyndApiError::Graphql { errors }),
            Self::Empty => Err(SyndApiError::UnexpectedResponse {
                context: "response does not contain data and errors",
            }),
        }
    }
}

impl<T> AcceptedGraphqlData<T> {
    pub(super) fn warn_partial_errors(&self) {
        if let Self::Partial { errors, .. } = self {
            warn!(?errors, "GraphQL query returned partial errors");
        }
    }

    pub(super) fn into_data(self) -> T {
        match self {
            Self::Complete(data) | Self::Partial { data, .. } => data,
        }
    }
}

impl<T: DeserializeOwned> TryFrom<Response<Box<RawValue>>> for GraphqlOutcome<T> {
    type Error = SyndApiError;

    fn try_from(response: Response<Box<RawValue>>) -> Result<Self, Self::Error> {
        let errors = response.errors.unwrap_or_default();
        // A resolver error can leave null fields inside data that the operation requires.
        let data = response
            .data
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose();
        match (data, errors.is_empty()) {
            (Ok(Some(data)), true) => Ok(Self::Complete(data)),
            (Ok(Some(data)), false) => Ok(Self::Partial { data, errors }),
            (Ok(None) | Err(_), false) => Ok(Self::Rejected { errors }),
            (Ok(None), true) => Ok(Self::Empty),
            (Err(error), true) => Err(SyndApiError::Json(error)),
        }
    }
}

impl Client {
    pub(super) async fn execute_graphql<Variables, ResponseData>(
        &self,
        request: &GraphqlRequest<Variables>,
    ) -> Result<GraphqlOutcome<ResponseData>, SyndApiError>
    where
        Variables: Serialize + Debug,
        ResponseData: DeserializeOwned + Debug,
    {
        let mut request = self
            .client
            .post(self.endpoint.join(GRAPHQL_PATH)?)
            .json(request)
            .build()
            .map_err(SyndApiError::BuildRequest)?;
        self.authentication
            .apply_authorization_header(request.headers_mut())?;

        synd_support::o11y::opentelemetry::http::inject_with_baggage(
            &Span::current().context(),
            request.headers_mut(),
            std::iter::once(synd_support::o11y::request_id_key_value()),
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

        response.try_into()
    }
}

#[cfg(test)]
mod tests {
    use graphql_client::Response;
    use serde::Deserialize;

    use super::{GraphqlOutcome, SyndApiError};

    #[derive(Deserialize)]
    struct Data {
        count: u32,
    }

    #[test]
    fn partial_response_preserves_usable_data_and_errors() {
        let response = serde_json::from_str::<Response<_>>(
            r#"{"data":{"count":7},"errors":[{"message":"field failed"}]}"#,
        )
        .unwrap();
        let outcome = GraphqlOutcome::<Data>::try_from(response).unwrap();
        assert!(matches!(
            outcome,
            GraphqlOutcome::Partial { data: Data { count: 7 }, errors }
                if errors[0].message == "field failed"
        ));
    }

    #[test]
    fn malformed_data_without_graphql_errors_is_a_decode_error() {
        let response = serde_json::from_str::<Response<_>>(r#"{"data":{"count":null}}"#).unwrap();
        assert!(matches!(
            GraphqlOutcome::<Data>::try_from(response),
            Err(SyndApiError::Json(_))
        ));
    }
}
