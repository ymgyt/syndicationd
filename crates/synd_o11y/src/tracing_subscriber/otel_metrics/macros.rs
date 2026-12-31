#[macro_export]
macro_rules! metric {
    ($($tt:tt)* ) => { $crate::tracing_subscriber::otel_metrics::__tracing_event!(
        target: $crate::tracing_subscriber::otel_metrics::METRICS_EVENT_TARGET,
        $crate::tracing_subscriber::otel_metrics::__TracingLevel::INFO,
        $($tt)*
    );}
}
