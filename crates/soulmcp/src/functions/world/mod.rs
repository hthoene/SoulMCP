//! What a world looks like.

mod area;
mod blocks;
mod heights;
mod map;

use super::Entry;

pub const GROUP: &[Entry] = &[
    Entry::of::<blocks::Blocks>(),
    Entry::of::<heights::Heights>(),
    Entry::of::<map::Map>(),
];
