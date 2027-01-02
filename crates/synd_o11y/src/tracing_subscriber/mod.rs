use std::borrow::Cow;

use opentelemetry_sdk::{logs, trace};
use tracing::Subscriber;
use tracing_subscriber::{Layer, registry::LookupSpan};

use crate::OpenTelemetryGuard;

pub mod audit;
pub mod initializer;
pub mod otel_log;
pub mod otel_trace;

#[cfg(test)]
#[track_caller]
fn normalize_sdk_version(
    resource: &mut Option<opentelemetry_proto::tonic::resource::v1::Resource>,
) {
    use opentelemetry_proto::tonic::common::v1::any_value::Value;

    let resource = resource.as_mut().expect("missing exported resource");
    let version = resource
        .attributes
        .iter_mut()
        .find(|attribute| attribute.key == "telemetry.sdk.version")
        .and_then(|attribute| attribute.value.as_mut())
        .and_then(|value| value.value.as_mut());
    let Some(Value::StringValue(version)) = version else {
        panic!("missing string value for telemetry.sdk.version");
    };
    assert!(!version.trim().is_empty(), "empty telemetry.sdk.version");
    *version = "[SDK_VERSION]".into();
}

/// Exports traces and logs with a shared `OpenTelemetry` resource.
pub fn opentelemetry_layer<S>(
    endpoint: impl Into<String>,
    service_name: impl Into<Cow<'static, str>>,
    service_version: impl Into<Cow<'static, str>>,
    trace_sampler_ratio: f64,
) -> (impl Layer<S>, OpenTelemetryGuard)
where
    S: Subscriber + for<'span> LookupSpan<'span>,
{
    let endpoint = endpoint.into();
    let resource = crate::opentelemetry::resource(service_name, service_version);

    let (trace_layer, tracer_provider) = {
        let trace_batch_config = trace::BatchConfigBuilder::default().build();
        otel_trace::layer(
            endpoint.clone(),
            resource.clone(),
            trace_sampler_ratio,
            trace_batch_config,
        )
    };

    let (log_layer, logger_provider) = {
        let log_batch_config = logs::BatchConfigBuilder::default().build();
        otel_log::layer(endpoint, resource, log_batch_config)
    };

    let guard = OpenTelemetryGuard {
        tracer_provider,
        logger_provider,
    };

    (trace_layer.and_then(log_layer), guard)
}
