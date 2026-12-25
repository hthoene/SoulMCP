//! Taking back what an agent has done.
//!
//! A way to do so is a file here with a [`Way`], and its line in [`WAYS`]. A function that changes
//! something calls [`Call::can_undo`] with the [`How`](soulmcp_core::undo::How) of that way before
//! it begins.

mod again;
mod list;
mod run;
mod world;

use serde_json::Value;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::Undo;

use super::Entry;

#[allow(unused_imports, reason = "for the functions that change something")]
pub use again::again;
pub use world::{KEPT, world};

pub const GROUP: &[Entry] = &[Entry::of::<list::List>(), Entry::of::<run::Run>()];

/// A way to take something back.
struct Way {
    /// Its name in the files of the entries.
    kind: &'static str,
    /// Takes it back, or changes nothing. `data` is what the entry has kept for it. The answer is
    /// what the agent should know of the way back, if anything.
    back: fn(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop>,
}

const WAYS: &[Way] = &[again::WAY, world::WAY];
