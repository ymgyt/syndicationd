use std::time::Duration;

use async_graphql::dataloader::DataLoader;
use axum::{
    BoxError, Extension, Router,
    error_handling::HandleErrorLayer,
    http::{StatusCode, header::AUTHORIZATION},
    response::IntoResponse,
    routing::{get, post},
};
#[cfg(unix)]
use tokio::net::UnixListener;
use tokio_metrics::TaskMonitor;
use tokio_util::task::TaskTracker;
use tower::{ServiceBuilder, limit::ConcurrencyLimitLayer, timeout::TimeoutLayer};
use tower_http::{
    cors::CorsLayer, limit::RequestBodyLimitLayer, sensitive_headers::SetSensitiveHeadersLayer,
};
use tracing::debug;

#[cfg(unix)]
use crate::session::{DaemonSessionSweeper, DaemonSessions};
use crate::{
    Result, config,
    dependency::Dependency,
    gql::{self, SyndSchema},
    serve::layer::{request_metrics::RequestMetricsLayer, trace},
    shutdown::Shutdown,
};

mod probe;
mod session;

pub mod layer;

pub struct ServeOptions {
    pub timeout: Duration,
    pub body_limit_bytes: usize,
    pub concurrency_limit: usize,
}

impl Default for ServeOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            body_limit_bytes: config::serve::DEFAULT_REQUEST_BODY_LIMIT_BYTES,
            concurrency_limit: config::serve::DEFAULT_REQUEST_CONCURRENCY_LIMIT,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Context {
    pub gql_monitor: TaskMonitor,
    pub schema: SyndSchema,
}

#[cfg(unix)]
pub async fn serve_unix(
    listener: UnixListener,
    dep: Dependency,
    sessions: DaemonSessions,
    shutdown: Shutdown,
) -> Result<()> {
    let graphql_tasks = TaskTracker::new();
    let router = build_service(dep, &shutdown, graphql_tasks.clone());
    let shutdown_requested = shutdown.cancellation_token();
    let _session_sweeper =
        DaemonSessionSweeper::new(sessions.clone(), shutdown_requested.clone()).spawn();
    let router = router
        .route("/session/open", post(session::open))
        .route("/session/renew", post(session::renew))
        .route("/session/close", post(session::close))
        .route(protocol::daemon::STATUS_PATH, get(control::status))
        .route("/daemon/shutdown", post(control::shutdown))
        .layer(Extension(sessions))
        .layer(Extension(graphql_tasks.clone()))
        .layer(Extension(shutdown.clone()));

    debug!("Serving on Unix socket");

    let result = axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            shutdown_requested.cancelled().await;
        })
        .await;

    // Upgraded connections and data loader batches can outlive HTTP requests.
    shutdown.shutdown();
    graphql_tasks.close();
    graphql_tasks.wait().await;
    result?;
    debug!("Unix socket server shutdown complete");

    Ok(())
}

fn build_service(dep: Dependency, shutdown: &Shutdown, graphql_tasks: TaskTracker) -> Router {
    let Dependency {
        registry,
        serve_options:
            ServeOptions {
                timeout: request_timeout,
                body_limit_bytes: request_body_limit_bytes,
                concurrency_limit,
            },
        monitors,
    } = dep;

    let cx = Context {
        gql_monitor: monitors.graphql_task_monitor(),
        schema: gql::schema_builder()
            .data(DataLoader::new(
                gql::RegistryLoader(registry.clone()),
                move |batch| graphql_tasks.spawn(batch),
            ))
            .data(registry)
            .finish(),
    };

    tokio::spawn(monitors.emit_metrics(
        config::metrics::MONITOR_INTERVAL,
        shutdown.cancellation_token(),
    ));

    Router::new()
        .route("/graphql", post(gql::handler::graphql))
        .route("/graphql/ws", get(gql::handler::graphql_ws))
        .layer(Extension(cx))
        .route("/graphql", get(gql::handler::graphiql))
        .layer(
            ServiceBuilder::new()
                .layer(SetSensitiveHeadersLayer::new(std::iter::once(
                    AUTHORIZATION,
                )))
                .layer(trace::layer())
                .layer(HandleErrorLayer::new(handle_middleware_error))
                .layer(TimeoutLayer::new(request_timeout))
                .layer(ConcurrencyLimitLayer::new(concurrency_limit))
                .layer(RequestBodyLimitLayer::new(request_body_limit_bytes))
                .layer(CorsLayer::new()),
        )
        .route(config::serve::HEALTH_CHECK_PATH, get(probe::healthcheck))
        .layer(RequestMetricsLayer::new())
        .fallback(not_found)
}

mod control {
    use axum::{Extension, Json, http::StatusCode};
    use protocol::daemon::DaemonStatusResponse;

    use crate::session::DaemonSessions;
    use crate::shutdown::{Shutdown, ShutdownReason};

    pub(super) async fn status(
        Extension(sessions): Extension<DaemonSessions>,
    ) -> Json<DaemonStatusResponse> {
        Json(DaemonStatusResponse::new(sessions.status()))
    }

    pub(super) async fn shutdown(Extension(shutdown): Extension<Shutdown>) -> StatusCode {
        shutdown.shutdown_with_reason(ShutdownReason::ApiRequest);
        StatusCode::ACCEPTED
    }
}

async fn handle_middleware_error(err: BoxError) -> (StatusCode, String) {
    if err.is::<tower::timeout::error::Elapsed>() {
        (
            StatusCode::REQUEST_TIMEOUT,
            "Request took too long".to_string(),
        )
    } else {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Unhandled internal error: {err}"),
        )
    }
}

async fn not_found() -> impl IntoResponse {
    StatusCode::NOT_FOUND
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn error_mapping() {
        assert_eq!(
            handle_middleware_error(Box::new(tower::timeout::error::Elapsed::new()))
                .await
                .0,
            StatusCode::REQUEST_TIMEOUT
        );
        assert_eq!(
            handle_middleware_error(Box::new(std::io::Error::from(
                std::io::ErrorKind::OutOfMemory
            )))
            .await
            .0,
            StatusCode::INTERNAL_SERVER_ERROR,
        );

        assert_eq!(
            not_found().await.into_response().status(),
            StatusCode::NOT_FOUND
        );
    }
}
