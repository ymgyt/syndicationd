#![warn(rustdoc::broken_intra_doc_links)]

mod client;
mod error;
pub mod payload;
mod scalar;

pub use client::{Client, ClientOptions, FeedEventWatch};
pub use error::{Retryability, SyndApiError};
pub use payload::event::Event;
pub use scalar::{FeedUrl, FeedUrlError, Rfc3339Time};
pub use synd_domain::Entry;
pub use synd_feed::types::SubscriptionLabels;
