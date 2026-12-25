use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::worlds::environment;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::players::{ids, listed, names, question};
use super::super::{Own, Reply};
use super::extra::{self, alone};
use crate::heard;

record! {
    /// Which world, and what shall become of it.
    pub struct Input {
        /// Its name, from worlds.list.
        world: String,
        /// `true` loads it, `false` unloads it.
        loaded: bool = true,
        /// `normal`, `nether` or `the_end`; only for a world another server has made.
        environment: Option<String>,
    }
}

record! {
    /// How it is now.
    pub struct Answer {
        /// What other functions call it.
        name: String,
        /// Whether it is loaded.
        loaded: bool,
        /// Whether that was so before.
        already: bool,
        /// Players who were in it and are now where the main world begins.
        moved_players: Vec<String>,
    }
}

pub struct Load;

impl Own for Load {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Loads a world that is on the disk, or saves and unloads one: `loaded: false`. \
            Players in it go to the main world. Nothing of the world is lost, and after a restart \
            the server loads the worlds it loads by itself.";
        Tool::change("worlds.load", text)
            .title("Load or unload a world")
            .long()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let extra = extra::find(call, &input.world)?;
        kind(input.environment.as_deref())?;
        if heard::is_backup_running() {
            return Err(Stop::refused(
                "A backup is running. Try again when it is done.",
            ));
        }
        let Some(world) = extra.world.filter(|_| !input.loaded) else {
            return Ok(Some(format!("Load the world {}.", extra.name).into()));
        };
        let (name, players) = (&extra.name, extra::players(world));
        let text = if players.is_empty() {
            format!("Unload the world {name}: nobody is in it.")
        } else {
            let whom = listed(&names(&players));
            format!("Unload the world {name}. Players in it, who go to the main world: {whom}.")
        };
        question(call, ids(&players), text.into())
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let _alone = alone()?;
        let mut extra = extra::find(call, &input.world)?;
        let already = extra.world.is_some() == input.loaded;
        let mut moved_players = Vec::new();
        match extra.world {
            Some(world) if !input.loaded => moved_players = extra::unload(call, &extra, world)?,
            None if input.loaded => {
                extra.environment = kind(input.environment.as_deref())?.or(extra.environment);
                extra::load(call, &extra)?;
            }
            _ => {}
        }
        let answer = Answer {
            name: extra.name,
            loaded: input.loaded,
            already,
            moved_players,
        };
        Ok(answer.into())
    }
}

fn kind(name: Option<&str>) -> Result<Option<u32>, Stop> {
    Ok(Some(match name {
        None => return Ok(None),
        Some("normal") => environment::NORMAL,
        Some("nether") => environment::NETHER,
        Some("the_end") => environment::THE_END,
        Some(other) => {
            let why = format!("{other} is no environment: normal, nether or the_end.");
            return Err(Stop::Refused(why));
        }
    }))
}
