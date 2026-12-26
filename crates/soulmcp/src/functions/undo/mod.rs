//! Taking back what an agent has done.
//!
//! A way to do so is a file here with a [`Way`], and its line in [`WAYS`]. A function that changes
//! something calls [`Call::can_undo`] with the [`How`](soulmcp_core::undo::How) of that way before
//! it begins.

mod advancements;
mod again;
mod bans;
mod block;
mod bossbar;
mod changed;
mod datapack;
mod entities;
mod files;
mod list;
mod pages;
mod places;
pub mod room;
mod run;
mod scoreboard;
mod spawn_points;
mod world;

use serde_json::Value;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::Undo;

use super::Entry;

pub use advancements::advancement;
pub use again::again;
pub use bans::bans;
pub use block::{DATA as BLOCK_DATA, block};
pub use bossbar::bossbar;
pub use changed::changed;
pub use entities::{come_back, keep, removed, spawned};
pub use files::files;
pub use places::places;
pub use scoreboard::scoreboard;
pub use spawn_points::{SpawnPoint, spawn_points};
pub use world::{KEPT, world};

pub const GROUP: &[Entry] = &[Entry::of::<list::List>(), Entry::of::<run::Run>()];

/// A way to take something back.
struct Way {
    /// Its name in the files of the entries.
    kind: &'static str,
    /// Looks whether the key may do that now, and says what comes of it beside the end of what was
    /// done, such as who has to leave.
    check: fn(call: &Call<'_>, data: &Value) -> Result<Option<Question>, Stop>,
    /// Takes it back, or changes nothing. `data` is what the entry has kept for it. The answer is
    /// what the agent should know of the way back, if anything.
    back: fn(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop>,
}

const WAYS: &[Way] = &[
    advancements::WAY,
    again::WAY,
    bans::WAY,
    block::WAY,
    bossbar::WAY,
    changed::WAY,
    datapack::WAY,
    entities::REMOVED,
    entities::SPAWNED,
    files::WAY,
    pages::WAY,
    places::WAY,
    scoreboard::WAY,
    spawn_points::WAY,
    world::WAY,
];
