//! What has happened, for agents that wait for it.

mod wait;

use super::Entry;

pub const GROUP: &[Entry] = &[Entry::of::<wait::Wait>()];
