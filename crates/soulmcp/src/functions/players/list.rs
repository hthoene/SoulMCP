use std::collections::HashMap;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::{Uuid, game_mode};
use soulkit_server::sdk::{BlockPos, Player, World};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::{at as block, find, key, seen, short};
use super::super::tick::{failed, look};
use super::super::{Own, Reply};

record! {
    /// Whom to tell.
    pub struct Input {
        /// Only those in this world.
        world: Option<String>,
        /// How many, up to 200.
        limit: u32 = 50,
        /// Only those behind this name in the alphabet: `next` of the answer before.
        after: Option<String>,
    }
}

record! {
    /// Somebody in the game.
    pub struct Somebody {
        /// Their name.
        name: String,
        /// Their id, which stays when they change their name.
        uuid: String,
        /// The world they are in; missing if your key may not see it.
        world: Option<String>,
        /// Where they stand.
        position: Option<BlockPos>,
        /// `survival`, `creative`, `adventure` or `spectator`.
        mode: String,
        /// How long a message to them and back takes.
        ping_ms: i32,
        /// 20 is full, unless something has changed that.
        health: Option<f64>,
    }
}

record! {
    /// Who is in the game.
    pub struct Answer {
        /// How many there are in all.
        total: u32,
        /// Those of this page, by name.
        players: Vec<Somebody>,
        /// If there are more: what to give as `after` for them.
        next: Option<String>,
    }
}

pub struct List;

/// The word for a game mode.
pub fn mode(mode: u32) -> &'static str {
    match mode {
        game_mode::SURVIVAL => "survival",
        game_mode::CREATIVE => "creative",
        game_mode::ADVENTURE => "adventure",
        game_mode::SPECTATOR => "spectator",
        _ => "unknown",
    }
}

/// How well those in a world are. Whoever leaves meanwhile is left out.
fn health(call: &Call<'_>, world: World, of: Vec<Uuid>) -> Result<Vec<(u128, f64)>, Stop> {
    look(call, world, move |ctx, _| {
        let health = |id: &Uuid| {
            let entity = ctx.entity(*id);
            Some((id.to_u128(), entity.health().ok()?))
        };
        Ok(of.iter().filter_map(health).collect())
    })
}

impl Own for List {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Who is online: world, position, mode, health and how fast their connection is.";
        Tool::read("players.list", text).title("Players in the game")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let only = input
            .world
            .as_deref()
            .map(|name| find(call, Some(name)))
            .transpose()?;
        let positions = Player::positions().map_err(failed)?.into_iter();
        let is_there = |world| {
            only.as_ref()
                .is_none_or(|(only, _)| key(only.0) == key(world))
        };
        let mut found: Vec<_> = positions
            .filter(|at| is_there(at.world))
            .filter_map(|at| Some((Player::new(at.player).name().ok()?, at)))
            .collect();
        let total = u32::try_from(found.len()).unwrap_or(u32::MAX);
        let order = |name: &str| (name.to_lowercase(), name.to_owned());
        found.sort_by_key(|(name, _)| order(name));
        if let Some(after) = &input.after {
            found.retain(|(name, _)| order(name) > order(after));
        }
        let limit = input.limit.clamp(1, 200) as usize;
        let is_more = found.len() > limit;
        found.truncate(limit);

        let names: HashMap<_, _> = seen(call)
            .into_iter()
            .map(|(world, name)| (key(world.0), (world, name)))
            .collect();
        let mut healths = HashMap::new();
        for (world, _) in names.values() {
            let inside = found.iter().filter(|(_, at)| key(at.world) == key(world.0));
            let inside: Vec<_> = inside.map(|(_, at)| at.player).collect();
            if !inside.is_empty() {
                healths.extend(health(call, *world, inside)?);
            }
        }
        let players = found.into_iter().map(|(name, at)| {
            let player = Player::new(at.player);
            let info = player.info().ok();
            let world = names.get(&key(at.world));
            Somebody {
                name,
                uuid: soulkit::uuid::write(at.player.to_u128()),
                world: world.map(|(_, name)| name.clone()),
                position: world.map(|_| block(at.pos)),
                mode: mode(info.map_or(u32::MAX, |info| info.game_mode)).to_owned(),
                ping_ms: info.map_or(-1, |info| info.ping),
                health: healths.get(&at.player.to_u128()).copied().map(short),
            }
        });
        let players: Vec<_> = players.collect();
        let next = players
            .last()
            .filter(|_| is_more)
            .map(|last| last.name.clone());
        Ok(Answer {
            total,
            players,
            next,
        }
        .into())
    }
}
