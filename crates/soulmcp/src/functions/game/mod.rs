//! What there is in this version of the game.

mod facts;
mod lookup;
mod recipes;

use super::Entry;

pub const GROUP: &[Entry] = &[Entry::of::<lookup::Lookup>()];
