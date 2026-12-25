//! What a world looks like.

mod map;

use super::Entry;

pub const GROUP: &[Entry] = &[Entry::of::<map::Map>()];
