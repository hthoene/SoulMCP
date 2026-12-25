//! Backups of the worlds.

mod create;

use super::Entry;

pub const GROUP: &[Entry] = &[Entry::of::<create::Create>()];
