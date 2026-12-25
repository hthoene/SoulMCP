use std::collections::BTreeMap;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::BlockPos;
use soulkit_server::sdk::abi::worlds::weather;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::{at, find, key, loaded, players, short};
use super::super::tick::{failed, look};
use super::super::{Own, Reply};
use super::set::rules;

/// Ticks of a day.
pub const DAY: i64 = 24_000;

/// By the numbers the game has for them.
pub const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];

/// The name of a difficulty.
pub fn difficulty(number: i64) -> &'static str {
    let place = usize::try_from(number).ok();
    let name = place.and_then(|place| DIFFICULTIES.get(place));
    name.copied().unwrap_or("hard")
}

/// The name of a weather.
pub const fn sky(number: u32) -> &'static str {
    match number {
        weather::RAIN => "rain",
        weather::THUNDER => "thunder",
        _ => "clear",
    }
}

record! {
    /// Which world.
    pub struct Input {
        /// Its name or id; without it the main world.
        world: Option<String>,
    }
}

record! {
    /// The border of a world.
    pub struct Border {
        /// The x of its middle.
        x: f64,
        /// The z of its middle.
        z: f64,
        /// From one side to the other in blocks.
        width: f64,
    }
}

record! {
    /// A world.
    pub struct Answer {
        /// What other functions call it.
        name: String,
        /// What the game calls it, such as `minecraft:the_nether`.
        id: String,
        /// The lowest block.
        lowest_y: i32,
        /// The highest block.
        highest_y: i32,
        /// Where players begin.
        spawn: BlockPos,
        /// Players in it.
        players: u32,
        /// Chunks that are loaded.
        loaded_chunks: u32,
        /// Blocks with data, such as chests, in loaded chunks.
        block_entities: i64,
        /// The border.
        border: Border,
        /// How many days have passed.
        day: i64,
        /// The time of day in ticks: 0 is morning, 6000 noon, 13000 night, 24000 the next morning.
        time: i64,
        /// `clear`, `rain` or `thunder`.
        weather: String,
        /// `peaceful`, `easy`, `normal` or `hard`.
        difficulty: String,
        /// Whether whoever dies is out.
        hardcore: bool,
        /// The game rules with their values.
        rules: BTreeMap<String, String>,
    }
}

pub struct Get;

impl Own for Get {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Everything about one world: size, spawn, border, time, weather, difficulty and \
            game rules.";
        Tool::read("worlds.get", text).title("One world")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let mut heights = (0, 0);
        let info = world.info(|info| {
            let height = i32::try_from(info.height).unwrap_or_default();
            heights = (info.min_y, info.min_y + height - 1);
        });
        info.map_err(failed)?;
        let copied = look(call, world, move |ctx, world| {
            let state = (
                world.block_entities()?,
                world.difficulty()?,
                world.hardcore()?,
            );
            Ok((
                loaded(ctx, world.world())?.len(),
                world.spawn_point()?,
                world.border()?,
                state,
            ))
        })?;
        let (chunks, spawn, border, (block_entities, hard, hardcore)) = copied;
        let time = world.time().map_err(failed)?;
        let now = world.weather().map_err(failed)?;
        let rules = rules().into_iter().filter_map(|rule| {
            let value = world.game_rule(&rule).ok()?;
            Some((rule, value))
        });
        let answer = Answer {
            name,
            id: world.dimension().map_err(failed)?,
            lowest_y: heights.0,
            highest_y: heights.1,
            spawn: at(spawn.pos),
            players: players().get(&key(world.0)).copied().unwrap_or_default(),
            loaded_chunks: u32::try_from(chunks).unwrap_or(u32::MAX),
            block_entities,
            border: Border {
                x: short(border.center_x),
                z: short(border.center_z),
                width: short(border.diameter),
            },
            day: time.div_euclid(DAY),
            time: time.rem_euclid(DAY),
            weather: sky(now.weather).to_owned(),
            difficulty: difficulty(hard).to_owned(),
            hardcore,
            rules: rules.collect(),
        };
        Ok(answer.into())
    }
}
