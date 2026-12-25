//! Work that ends later.

mod wait;

use super::Entry;

pub const GROUP: &[Entry] = &[Entry::of::<wait::Wait>()];
