#![warn(rustdoc::broken_intra_doc_links)]

mod client;
mod error;
pub mod payload;
mod scalar;

pub use client::{Client, ClientOptions, FeedEventWatch};
pub use domain::{Entry, feed::entry::Excerpt};
pub use error::{Retryability, SyndApiError};
pub use feed::types::SubscriptionLabels;
pub use payload::event::Event;
pub use scalar::{FeedUrl, FeedUrlError, Rfc3339Time};
