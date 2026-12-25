//! How the server is doing.

mod crowded;
mod figures;
pub mod restart;
mod set;
mod status;

use super::Entry;

pub const GROUP: &[Entry] = &[
    Entry::of::<crowded::Crowded>(),
    Entry::of::<restart::Restart>(),
    Entry::of::<set::Set>(),
    Entry::of::<status::Status>(),
];
