//! The scoreboard: objectives, scores and teams.

mod change;
mod kept;
mod read;

use soulkit_server::sdk::scoreboard::DisplaySlot;

use super::Entry;

pub use kept::Before;

pub const GROUP: &[Entry] = &[Entry::of::<change::Change>(), Entry::of::<read::Read>()];

/// The name of a slot, as commands write it.
fn slot(slot: DisplaySlot) -> String {
    match slot {
        DisplaySlot::List => "list".to_owned(),
        DisplaySlot::Sidebar => "sidebar".to_owned(),
        DisplaySlot::BelowName => "below-name".to_owned(),
        DisplaySlot::TeamSidebar(color) => format!("sidebar.team.{}", color.name()),
    }
}
