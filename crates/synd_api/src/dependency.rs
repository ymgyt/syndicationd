use axum_server::tls_rustls::RustlsConfig;
pub use synd_registry::FeedRegistry as LiveFeedRegistry;

use crate::{
    monitor::Monitors,
    serve::{ServeOptions, auth::Authenticator},
};

pub struct Dependency {
    pub authenticator: Authenticator,
    pub registry: LiveFeedRegistry,
    pub tls_config: Option<RustlsConfig>,
    pub serve_options: ServeOptions,
    pub monitors: Monitors,
}

impl Dependency {
    pub fn new(
        authenticator: Authenticator,
        registry: LiveFeedRegistry,
        tls_config: Option<RustlsConfig>,
        serve_options: impl Into<ServeOptions>,
    ) -> Self {
        Self {
            authenticator,
            registry,
            tls_config,
            serve_options: serve_options.into(),
            monitors: Monitors::new(),
        }
    }
}
