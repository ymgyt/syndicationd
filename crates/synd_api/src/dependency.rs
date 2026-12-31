pub use synd_registry::FeedRegistry as LiveFeedRegistry;

use crate::{monitor::Monitors, serve::ServeOptions};

pub struct Dependency {
    pub registry: LiveFeedRegistry,
    pub serve_options: ServeOptions,
    pub monitors: Monitors,
}

impl Dependency {
    pub fn new(registry: LiveFeedRegistry, serve_options: impl Into<ServeOptions>) -> Self {
        Self {
            registry,
            serve_options: serve_options.into(),
            monitors: Monitors::new(),
        }
    }
}
