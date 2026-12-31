pub use synd_domain::feed::{Feed, FeedId};

mod pipeline;
mod projection;
pub mod query;
mod resolver;
mod source;
mod update;

pub use projection::FeedProj;
pub(crate) use resolver::FeedResolver;
pub(crate) use source::FeedSource;
pub use update::{FeedUpdate, FeedUpdateError};
