//! What the server has written down.

mod read;

use super::Entry;

pub use read::last;

pub const GROUP: &[Entry] = &[Entry::of::<read::Read>()];
