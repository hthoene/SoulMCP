use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::{key, loaded, players, seen};
use super::super::tick::{failed, look};
use super::super::{Own, Reply};
use super::extra;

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
    /// The worlds of the server.
    pub struct Answer {
        /// All that are loaded, the main world first.
        worlds: Vec<Short>,
        /// The names of those that are only on the disk.
        not_loaded: Vec<String>,
    }
}

pub struct List;

impl Own for List {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The worlds of the server, with players and chunks. worlds.get tells more of one that is \
             loaded.";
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
        let others = extra::all(call)?.into_values();
        let not_loaded = others.filter(|extra| extra.world.is_none());
        let not_loaded = not_loaded.map(|extra| extra.name).collect();
        Ok(Answer { worlds, not_loaded }.into())
    }
}
