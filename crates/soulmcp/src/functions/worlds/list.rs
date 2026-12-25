use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::{key, loaded, players, seen};
use super::super::tick::{failed, look};
use super::super::{Own, Reply};

record! {
    /// A world in short.
    pub struct Short {
        /// What other functions call it.
        name: String,
        /// What the game calls it, such as `minecraft:the_nether`.
        id: String,
        /// Players in it.
        players: u32,
        /// Chunks that are loaded.
        loaded_chunks: u32,
    }
}

record! {
    /// The worlds that are loaded.
    pub struct Answer {
        /// All of them, the main world first.
        worlds: Vec<Short>,
    }
}

pub struct List;

impl Own for List {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text =
            "The worlds that are loaded, with players and chunks. worlds.get tells more of one.";
        Tool::read("worlds.list", text).title("Worlds")
    }

    fn run(call: &Call<'_>, (): ()) -> Result<Reply<Answer>, Stop> {
        let players = players();
        let mut worlds = Vec::new();
        for (world, name) in seen(call) {
            let chunks = look(call, world, move |ctx, _| Ok(loaded(ctx, world)?.len()))?;
            worlds.push(Short {
                name,
                id: world.dimension().map_err(failed)?,
                players: players.get(&key(world.0)).copied().unwrap_or_default(),
                loaded_chunks: u32::try_from(chunks).unwrap_or(u32::MAX),
            });
        }
        Ok(Answer { worlds }.into())
    }
}
