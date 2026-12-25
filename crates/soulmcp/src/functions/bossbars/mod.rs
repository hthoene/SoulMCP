//! The bars at the top of the screen.

mod list;
mod set;

use soulkit_server::sdk::bossbar::{BarColor, BarStyle};

use super::Entry;

pub use set::Bar;

pub const GROUP: &[Entry] = &[Entry::of::<list::List>(), Entry::of::<set::Set>()];

const COLORS: [(&str, BarColor); 7] = [
    ("blue", BarColor::Blue),
    ("green", BarColor::Green),
    ("pink", BarColor::Pink),
    ("purple", BarColor::Purple),
    ("red", BarColor::Red),
    ("white", BarColor::White),
    ("yellow", BarColor::Yellow),
];

/// Into how many parts a bar is divided.
const PARTS: [(u32, BarStyle); 5] = [
    (1, BarStyle::Progress),
    (6, BarStyle::Notched6),
    (10, BarStyle::Notched10),
    (12, BarStyle::Notched12),
    (20, BarStyle::Notched20),
];

fn color(of: BarColor) -> &'static str {
    let mut all = COLORS.iter();
    all.find(|(_, color)| *color == of)
        .map_or("white", |(name, _)| name)
}

fn parts(of: BarStyle) -> u32 {
    let mut all = PARTS.iter();
    all.find(|(_, style)| *style == of)
        .map_or(1, |(parts, _)| *parts)
}
