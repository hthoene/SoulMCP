//! What the server has written down.

mod read;

use super::Entry;

pub const GROUP: &[Entry] = &[Entry::of::<read::Read>()];
