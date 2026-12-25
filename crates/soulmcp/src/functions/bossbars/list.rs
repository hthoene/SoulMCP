use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::bossbar::KeyedBossBar;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::players::Known;
use super::super::strangers::{Quote, letters};
use super::super::tick::failed;
use super::super::{Own, Reply};
use super::{color, parts};

/// Bars that are told.
const MOST: usize = 100;
/// Players of one bar whose names are told.
const MOST_NAMES: usize = 20;

record! {
    /// A bar.
    pub struct Row {
        /// Its id.
        id: String,
        /// What stands above it.
        text: Quote,
        /// How far it is filled.
        value: i32,
        /// The value at which it is full.
        max: i32,
        /// Its color.
        color: String,
        /// Into how many parts it is divided; 1 is one line.
        parts: u32,
        /// Whether it is switched on.
        visible: bool,
        /// How many players it is shown to.
        shown_to: u32,
        /// Some of them.
        players: Vec<String>,
    }
}

record! {
    /// The bars.
    pub struct Answer {
        /// How many there are.
        total: u32,
        /// Up to 100 of them.
        bars: Vec<Row>,
    }
}

pub struct List;

fn row(call: &Call<'_>, bar: &KeyedBossBar) -> soulkit_server::sdk::Result<Row> {
    let (state, players) = (bar.state()?, bar.players()?);
    let name = |id: &soulkit_server::sdk::Uuid| Known::of(*id).name;
    Ok(Row {
        id: bar.key().to_owned(),
        text: Quote::new(call, "text of a boss bar", &letters(bar.name()?.as_str())),
        value: state.value,
        max: state.max,
        color: color(state.color).to_owned(),
        parts: parts(state.style),
        visible: state.visible,
        shown_to: u32::try_from(players.len()).unwrap_or(u32::MAX),
        players: players.iter().take(MOST_NAMES).map(name).collect(),
    })
}

impl Own for List {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The boss bars at the top of the screen that commands, plugins or you have made, and the players that see \
            them. Those of a wither or a dragon are not among them.";
        Tool::read("bossbars.list", text).title("Boss bars")
    }

    fn run(call: &Call<'_>, (): ()) -> Result<Reply<Answer>, Stop> {
        let all = KeyedBossBar::all().map_err(failed)?;
        // One that goes meanwhile is left out.
        let bars = all.iter().take(MOST).filter_map(|bar| row(call, bar).ok());
        let answer = Answer {
            total: u32::try_from(all.len()).unwrap_or(u32::MAX),
            bars: bars.collect(),
        };
        Ok(answer.into())
    }
}
