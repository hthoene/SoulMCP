//! Data packs.

pub mod change;
mod list;
pub mod reload;
mod switch;
mod write;

use super::Entry;

pub const GROUP: &[Entry] = &[
    Entry::of::<list::List>(),
    Entry::of::<switch::Switch>(),
    Entry::of::<write::Write>(),
];
