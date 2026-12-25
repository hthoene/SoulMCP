//! What is said.

mod ear;
mod read;
mod say;

use super::Entry;

pub use ear::{follow, listen};

pub const GROUP: &[Entry] = &[Entry::of::<read::Read>(), Entry::of::<say::Say>()];
