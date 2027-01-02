use registry::FeedRegistry;

use crate::serve::ServeOptions;

pub struct Dependency {
    pub registry: FeedRegistry,
    pub serve_options: ServeOptions,
}

impl Dependency {
    pub fn new(registry: FeedRegistry, serve_options: impl Into<ServeOptions>) -> Self {
        Self {
            registry,
            serve_options: serve_options.into(),
        }
    }
}
