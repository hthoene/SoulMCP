//! What is said.

mod delete;
mod ear;
mod read;
mod say;

use super::Entry;

pub use ear::{follow, listen};

pub const GROUP: &[Entry] = &[
    Entry::of::<delete::Delete>(),
    Entry::of::<read::Read>(),
    Entry::of::<say::Say>(),
];
