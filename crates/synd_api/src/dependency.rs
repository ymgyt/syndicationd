use registry::FeedRegistry;

use crate::{monitor::Monitors, serve::ServeOptions};

pub struct Dependency {
    pub registry: FeedRegistry,
    pub serve_options: ServeOptions,
    pub monitors: Monitors,
}

impl Dependency {
    pub fn new(registry: FeedRegistry, serve_options: impl Into<ServeOptions>) -> Self {
        Self {
            registry,
            serve_options: serve_options.into(),
            monitors: Monitors::new(),
        }
    }
}
