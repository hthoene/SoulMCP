//! The worlds of the server.

mod get;
mod list;

use super::Entry;

pub const GROUP: &[Entry] = &[Entry::of::<get::Get>(), Entry::of::<list::List>()];
