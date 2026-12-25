use std::collections::BTreeMap;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::worlds::weather;
use soulkit_server::sdk::{
    BlockPos, ErrorCode, Location, Vec3, World, WorldMut, registry_entries, server_rule,
};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::New;

use super::super::places::{at, find, is_loaded, seen};
use super::super::tick::{failed, look};
use super::super::undo::again;
use super::super::{Own, Reply};
use super::get::{DAY, DIFFICULTIES, difficulty, sky};

/// The game lets no border be wider, nor lie further away.
const WIDEST: f64 = 59_999_968.0;
const FURTHEST: f64 = 29_999_984.0;
const TICKS: u32 = 20;

record! {
    /// The border of a world.
    pub struct Border {
        /// The x of its middle; without it that stays.
        x: Option<f64>,
        /// The z of its middle; without it that stays.
        z: Option<f64>,
        /// From one side to the other in blocks.
        width: Option<f64>,
        /// Over how many seconds it grows or shrinks to that.
        seconds: u32 = 0,
    }
}

record! {
    /// What to change. What is left out stays as it is.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// The time of day in ticks: 0 is morning, 6000 noon, 13000 night.
        time: Option<i64>,
        /// The day, counted from 0. The moon follows it.
        day: Option<i64>,
        /// `clear`, `rain` or `thunder`.
        weather: Option<String>,
        /// How long that weather lasts; without it as the game likes.
        weather_seconds: Option<u32>,
        /// The border.
        border: Option<Border>,
        /// Where players begin.
        spawn: Option<BlockPos>,
        /// Where they look then, in degrees: 0 is south, 90 west.
        spawn_yaw: Option<f64>,
        /// `peaceful`, `easy`, `normal` or `hard`.
        difficulty: Option<String>,
        /// Game rules with their new values, as worlds.get lists them: `keep_inventory: "true"`.
        rules: Option<BTreeMap<String, String>>,
    }
}

/// Nothing to change.
const NOTHING: Input = Input {
    world: None,
    time: None,
    day: None,
    weather: None,
    weather_seconds: None,
    border: None,
    spawn: None,
    spawn_yaw: None,
    difficulty: None,
    rules: None,
};

record! {
    /// What was changed.
    pub struct Answer {
        /// The world.
        world: String,
        /// What it was before.
        before: Input,
        /// What this world shares with others: that has changed there, too.
        in_other_worlds: Vec<String>,
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

pub struct Set;

impl Own for Set {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Changes one world: time, such as day or night, weather, border, spawn, difficulty and \
            game rules, one or several at once. Others may share what is changed; the answer names it.";
        Tool::change("worlds.set", text)
            .title("Change a world")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<String>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        fits(world, input)?;
        let is_shared = !shared_names(input).is_empty() && is_limited(call) && shares(world);
        if is_shared {
            let why = "The worlds of this server share time, weather, difficulty and game rules, \
                and your key may not touch all of them.";
            return Err(Stop::refused(why));
        }
        let mut wanted = input.clone();
        wanted.world = None;
        Ok(Some(format!("Change the world {name}: {}", said(wanted))))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let mut before = now(call, world, &input)?;
        // If it belongs to all worlds, it has changed in any other one as well.
        let mut others = World::all().unwrap_or_default().into_iter();
        let other = others.find(|other| *other != world && is_loaded(*other));
        let shared = shared_only(&input);
        let elsewhere = other.map(|other| now(call, other, &shared)).transpose()?;
        let times = times(world);

        before.world = Some(name.clone());
        let kept = call.can_undo(New {
            about: format!("The world {name} was changed: {}", said(input.clone())),
            how: again("worlds.set", before.clone()),
            kept_bytes: None,
        })?;
        if let Err(why) = apply(call, world, &input) {
            // Some of it may be done already.
            return Err(match apply(call, world, &before) {
                Ok(()) => why,
                Err(again) => Stop::Unclear(format!("{} And: {}", words(why), words(again))),
            });
        }
        let undo = Some(kept.has_happened());
        let mut in_other_worlds = Vec::new();
        // What others do at the same moment looks alike, but no value goes on by itself that far.
        if input.time.is_some() || input.day.is_some() {
            let after = self::times(world);
            let is_changed = |(id, time): (&String, &i64)| {
                after
                    .get(id)
                    .is_some_and(|after| (after - time).abs() > 100)
            };
            if times.iter().any(is_changed) {
                in_other_worlds.push("time".to_owned());
            }
        }
        if let (Some(other), Some(elsewhere)) = (other, elsewhere) {
            let after = now(call, other, &shared)?;
            in_other_worlds.extend(changed(&elsewhere, &after).map(str::to_owned));
        }
        let answer = Answer {
            world: name,
            before,
            in_other_worlds,
            undo,
        };
        Ok(answer.into())
    }
}

fn words(stop: Stop) -> String {
    let (Stop::Refused(why) | Stop::Failed(why) | Stop::Unclear(why) | Stop::Ask(why)) = stop;
    why
}

/// The changes as a person reads them.
fn said(input: Input) -> String {
    let text = |place: BlockPos| format!("{} {} {}", place.x, place.y, place.z);
    let border = input.border.map(|border| {
        let middle = match (border.x, border.z) {
            (None, None) => String::new(),
            (x, z) => {
                let number =
                    |at: Option<f64>| at.map_or("the same".to_owned(), |at| at.to_string());
                format!(" around {}, {}", number(x), number(z))
            }
        };
        let width = border.width.map(|width| format!(" {width} wide"));
        format!("border{}{middle}", width.unwrap_or_default())
    });
    let rules = input.rules.unwrap_or_default().into_iter();
    let parts = [
        input.day.map(|day| format!("day {day}")),
        input.time.map(|time| format!("time {time}")),
        input.weather.map(|weather| format!("weather {weather}")),
        border,
        input.spawn.map(|spawn| format!("spawn {}", text(spawn))),
        input.spawn_yaw.map(|yaw| format!("spawn yaw {yaw}")),
        input
            .difficulty
            .map(|difficulty| format!("difficulty {difficulty}")),
    ];
    let rules = rules.map(|(rule, value)| format!("{rule} {value}"));
    parts
        .into_iter()
        .flatten()
        .chain(rules)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Which of the changes worlds may share.
fn shared_names(input: &Input) -> Vec<&'static str> {
    let all = [
        ("time", input.time.is_some() || input.day.is_some()),
        ("weather", input.weather.is_some()),
        ("difficulty", input.difficulty.is_some()),
        ("rules", input.rules.is_some()),
    ];
    all.into_iter()
        .filter(|(_, is_there)| *is_there)
        .map(|(name, _)| name)
        .collect()
}

/// The changes without what every world has for itself, and without the time.
fn shared_only(input: &Input) -> Input {
    Input {
        border: None,
        spawn: None,
        spawn_yaw: None,
        time: None,
        day: None,
        ..input.clone()
    }
}

/// Whether there are worlds the key may not touch.
fn is_limited(call: &Call<'_>) -> bool {
    let all = World::all().unwrap_or_default().into_iter();
    all.filter(|world| is_loaded(*world)).count() > seen(call).len()
}

/// Whether a world shares its values with others, as far as that can be told. The server decides it
/// at its start by the settings or by its plugins, and only what it sets shows it.
fn shares(world: World) -> bool {
    let setting = server_rule("worlds.separate-values").unwrap_or_default();
    match setting.trim_matches('"') {
        "true" => return false,
        "false" => return true,
        _ => {}
    }
    let sky = |world: World| {
        let sky = world.weather().ok()?;
        Some((sky.weather, sky.rain_time, sky.thunder_time, sky.clear_time))
    };
    let mut others = World::all().unwrap_or_default().into_iter();
    others.any(|other| {
        // Worlds of their own have weather of their own, whose clocks do not go alike.
        let is_same = |rule: &String| world.game_rule(rule).ok() == other.game_rule(rule).ok();
        other != world
            && is_loaded(other)
            && sky(world) == sky(other)
            && rules().iter().all(is_same)
    })
}

/// The names of all game rules, as worlds.get has them.
pub fn rules() -> Vec<String> {
    let rules = registry_entries("minecraft:game_rule")
        .unwrap_or_default()
        .into_iter();
    let short = |rule: String| {
        rule.strip_prefix("minecraft:")
            .map_or(rule.clone(), str::to_owned)
    };
    rules.map(short).collect()
}

/// Refuses what no world can have.
fn fits(world: World, input: &Input) -> Result<(), Stop> {
    let refused = |why: String| Err(Stop::Refused(why));
    if said(input.clone()).is_empty() {
        return refused("There is nothing to change: give at least one new value.".to_owned());
    }
    if input.time.is_some_and(|time| !(0..DAY).contains(&time)) {
        return refused(format!("The time of day goes from 0 to {}.", DAY - 1));
    }
    if input
        .day
        .is_some_and(|day| !(0..=10_000_000).contains(&day))
    {
        return refused("The day goes from 0 to 10000000.".to_owned());
    }
    if let Some(weather) = &input.weather {
        sky_of(weather)?;
    } else if input.weather_seconds.is_some() {
        return refused("weather-seconds needs a weather.".to_owned());
    }
    if input
        .weather_seconds
        .is_some_and(|seconds| !(1..=1_000_000).contains(&seconds))
    {
        return refused("weather-seconds goes from 1 to 1000000.".to_owned());
    }
    if let Some(border) = &input.border {
        if border
            .width
            .is_some_and(|width| !(1.0..=WIDEST).contains(&width))
        {
            return refused(format!("A border is 1 to {WIDEST} blocks wide."));
        }
        let is_far = |at: Option<f64>| at.is_some_and(|at| !(-FURTHEST..=FURTHEST).contains(&at));
        if is_far(border.x) || is_far(border.z) {
            return refused(format!(
                "The middle of a border is at most {FURTHEST} blocks away."
            ));
        }
        if border.x.is_none() && border.z.is_none() && border.width.is_none() {
            return refused("The border needs a new width, x or z.".to_owned());
        }
    }
    if input
        .spawn_yaw
        .is_some_and(|yaw| !(-360.0..=360.0).contains(&yaw))
    {
        return refused("spawn-yaw goes from -360 to 360 degrees.".to_owned());
    }
    if let Some(name) = &input.difficulty {
        difficulty_of(name)?;
    }
    for (rule, value) in input.rules.iter().flatten() {
        let now = world.game_rule(rule).map_err(|error| match error.code() {
            ErrorCode::NotFound => Stop::Refused(format!(
                "There is no game rule {rule}. worlds.get lists them."
            )),
            _ => failed(error),
        })?;
        let is_word = now == "true" || now == "false";
        let fits = if is_word {
            value == "true" || value == "false"
        } else {
            value.parse::<i32>().is_ok()
        };
        if !fits {
            let kind = if is_word {
                "true or false"
            } else {
                "a whole number"
            };
            return refused(format!("The game rule {rule} is {kind}, now {now}."));
        }
    }
    Ok(())
}

fn sky_of(name: &str) -> Result<u32, Stop> {
    match name {
        "clear" => Ok(weather::CLEAR),
        "rain" => Ok(weather::RAIN),
        "thunder" => Ok(weather::THUNDER),
        other => Err(Stop::Refused(format!(
            "{other} is no weather: clear, rain or thunder."
        ))),
    }
}

fn difficulty_of(name: &str) -> Result<i64, Stop> {
    let place = DIFFICULTIES.iter().position(|own| *own == name);
    let place = place.and_then(|place| i64::try_from(place).ok());
    place.ok_or_else(|| {
        Stop::Refused(format!(
            "{name} is no difficulty: {}.",
            DIFFICULTIES.join(", ")
        ))
    })
}

/// The values of a world that would be changed, as they are now.
fn now(call: &Call<'_>, world: World, input: &Input) -> Result<Input, Stop> {
    let mut before = NOTHING;
    if input.time.is_some() || input.day.is_some() {
        let time = world.time().map_err(failed)?;
        // Both, since the way back may be on another day.
        before.time = Some(time.rem_euclid(DAY));
        before.day = Some(time.div_euclid(DAY));
    }
    if input.weather.is_some() {
        let now = world.weather().map_err(failed)?;
        let ticks = if now.weather == weather::CLEAR {
            now.clear_time
        } else {
            now.rain_time
        };
        before.weather = Some(sky(now.weather).to_owned());
        // Without a time of its own the game goes on as it likes.
        let seconds = u32::try_from(ticks).unwrap_or_default() / TICKS;
        before.weather_seconds = Some(seconds).filter(|seconds| *seconds > 0);
    }
    for rule in input.rules.iter().flatten().map(|(rule, _)| rule) {
        let value = world.game_rule(rule).map_err(failed)?;
        before
            .rules
            .get_or_insert_default()
            .insert(rule.clone(), value);
    }
    let has_border = input.border.is_some();
    let has_spawn = input.spawn.is_some() || input.spawn_yaw.is_some();
    if !has_border && !has_spawn && input.difficulty.is_none() {
        return Ok(before);
    }
    let (border, spawn, hard) = look(call, world, |_, world| {
        Ok((world.border()?, world.spawn_point()?, world.difficulty()?))
    })?;
    if has_border {
        before.border = Some(Border {
            x: Some(border.center_x),
            z: Some(border.center_z),
            width: Some(border.diameter),
            seconds: 0,
        });
    }
    if has_spawn {
        before.spawn = Some(at(spawn.pos));
        before.spawn_yaw = Some(f64::from(spawn.yaw));
    }
    before.difficulty = input
        .difficulty
        .is_some()
        .then(|| difficulty(hard).to_owned());
    Ok(before)
}

/// Sets the values. If one fails, those before it are set.
fn apply(call: &Call<'_>, world: World, input: &Input) -> Result<(), Stop> {
    if input.time.is_some() || input.day.is_some() {
        let now = world.time().map_err(failed)?;
        let day = input.day.unwrap_or_else(|| now.div_euclid(DAY));
        let time = input.time.unwrap_or_else(|| now.rem_euclid(DAY));
        let set = world.set_time(day * DAY + time);
        set.map_err(|error| match error.code() {
            ErrorCode::NotFound => Stop::refused("This world has no time of day."),
            _ => failed(error),
        })?;
    }
    if let Some(weather) = &input.weather {
        let ticks = input
            .weather_seconds
            .and_then(|seconds| i32::try_from(seconds * TICKS).ok());
        // With -1 the game chooses.
        world
            .set_weather(sky_of(weather)?, ticks.unwrap_or(-1))
            .map_err(failed)?;
    }
    for (rule, value) in input.rules.iter().flatten() {
        let set = world.set_game_rule(rule, value);
        set.map_err(|error| {
            Stop::Refused(format!("The game rule {rule} cannot be {value}: {error}."))
        })?;
    }
    let difficulty = input.difficulty.as_deref().map(difficulty_of).transpose()?;
    let (border, spawn, yaw) = (input.border.clone(), input.spawn, input.spawn_yaw);
    if border.is_none() && spawn.is_none() && yaw.is_none() && difficulty.is_none() {
        return Ok(());
    }
    look(call, world, move |_, world| {
        if let Some(border) = border {
            set_border(world, &border)?;
        }
        if spawn.is_some() || yaw.is_some() {
            let now = world.spawn_point()?;
            world.set_spawn_point(&Location {
                pos: spawn.map_or(now.pos, |at| Vec3 {
                    x: f64::from(at.x),
                    y: f64::from(at.y),
                    z: f64::from(at.z),
                }),
                #[allow(clippy::cast_possible_truncation, reason = "degrees fit")]
                yaw: yaw.map_or(now.yaw, |yaw| yaw as f32),
                ..now
            })?;
        }
        difficulty.map_or(Ok(()), |difficulty| world.set_difficulty(difficulty))
    })
}

fn set_border(world: &WorldMut<'_>, new: &Border) -> soulkit_server::sdk::Result<()> {
    let mut border = world.border()?;
    border.center_x = new.x.unwrap_or(border.center_x);
    border.center_z = new.z.unwrap_or(border.center_z);
    if let Some(width) = new.width {
        let ticks = i64::from(new.seconds) * i64::from(TICKS);
        border.lerp_ticks = ticks;
        border.target = width;
        if ticks == 0 {
            border.diameter = width;
        }
    }
    world.set_border(&border)
}

/// The times of all other worlds. Those of one kind can have a common one.
fn times(world: World) -> BTreeMap<String, i64> {
    let all = World::all().unwrap_or_default().into_iter();
    let others = all.filter(|other| *other != world && is_loaded(*other));
    others
        .filter_map(|other| Some((other.dimension().ok()?, other.time().ok()?)))
        .collect()
}

/// What is not the same any more, without the time.
fn changed(before: &Input, after: &Input) -> impl Iterator<Item = &'static str> {
    let all = [
        ("weather", before.weather != after.weather),
        ("difficulty", before.difficulty != after.difficulty),
        ("rules", before.rules != after.rules),
    ];
    let changed = all.into_iter().filter(|(_, is_changed)| *is_changed);
    changed.map(|(name, _)| name)
}
