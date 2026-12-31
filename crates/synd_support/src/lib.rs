//! Shared support utilities for syndicationd crates.
#![warn(rustdoc::broken_intra_doc_links)]

#[cfg(feature = "conf")]
pub mod conf;
pub mod dirs;
pub mod fs;
pub mod io;
pub mod prelude;
pub mod time;
