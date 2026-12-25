//! Data packs.

mod list;

use super::Entry;

pub const GROUP: &[Entry] = &[Entry::of::<list::List>()];
