mod content;
pub use content::Content;

#[allow(
    clippy::module_inception,
    reason = "entry.rs owns the primary Entry value exposed by this first-class module"
)]
mod entry;
pub use entry::{Entry, EntryCategory};

mod id;
pub use id::{EntryId, EntryIdError};

mod synd;
pub use synd::{EntryIdMismatch, EntryOrderKey, SyndEntry, SyndEntryDiff};
