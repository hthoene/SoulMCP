//! What a world looks like.

mod area;
mod block;
mod blocks;
mod heights;
mod map;
mod put_block;
mod search;
mod view;

use std::sync::Mutex;

use super::Entry;

pub use area::Area;
pub use block::{Stack, stack};
pub use put_block::{State, seen, swap};

pub const GROUP: &[Entry] = &[
    Entry::of::<block::Block>(),
    Entry::of::<blocks::Blocks>(),
    Entry::of::<heights::Heights>(),
    Entry::of::<map::Map>(),
    Entry::of::<search::Search>(),
    Entry::of::<put_block::PutBlock>(),
    Entry::of::<view::View>(),
];

/// One picture at a time for the whole server.
static DRAWING: Mutex<()> = Mutex::new(());
