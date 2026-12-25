//! The worlds of the server.

mod delete;
pub mod extra;
mod find;
mod get;
mod list;
mod load;
mod set;

use super::Entry;

pub const GROUP: &[Entry] = &[
    Entry::of::<delete::Delete>(),
    Entry::of::<find::Find>(),
    Entry::of::<get::Get>(),
    Entry::of::<list::List>(),
    Entry::of::<load::Load>(),
    Entry::of::<set::Set>(),
];

/// What a plugin for many worlds does better, since it knows more of them than their folders. Where
/// it runs, these are left out.
pub const OF_SOULWORLDS: [&str; 2] = ["worlds.delete", "worlds.load"];
