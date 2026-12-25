//! How the server is doing.

mod crowded;
mod status;

use super::Entry;

pub const GROUP: &[Entry] = &[
    Entry::of::<crowded::Crowded>(),
    Entry::of::<status::Status>(),
];
