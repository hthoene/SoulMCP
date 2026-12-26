use std::collections::BTreeMap;
use std::fs;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::entities::prop;
use soulkit_server::sdk::nbt::{Compound, Nbt};
use soulkit_server::sdk::{BlockPos, ErrorCode, OfflinePlayer, Player, Vec3, World};
use soulmcp_core::gate::Call;
use soulmcp_core::players::{Banned, Statistics};
use soulmcp_core::time;
use soulmcp_core::told::Stop;

use super::super::places::{at, find, key, seen as worlds, short};
use super::super::tick::{failed, look};
use super::super::worlds::extra::server;
use super::super::{Own, Reply};
use super::access;
use super::bans::{self, One as Ban};
use super::list::mode;
use super::who::{self, Known};

/// Ticks of an hour.
const HOUR: f64 = 72_000.0;

record! {
    /// Whom to tell about.
    pub struct Input {
        /// Their name or UUID.
        player: String,
    }
}

record! {
    /// Where somebody comes back to life.
    pub struct SpawnPoint {
        /// The world.
        world: String,
        /// The bed or the block.
        position: BlockPos,
    }
}

record! {
    /// Everything about a player. Of one who is not in the game it is what was saved last.
    pub struct Answer {
        /// Their name.
        name: String,
        /// Their id, which stays when they change their name.
        uuid: String,
        /// Whether they are in the game now.
        online: bool,
        /// The day they were here for the first time; the time if your key sees private data.
        first_seen: Option<String>,
        /// The same for when they were here last. Missing while they are here.
        last_seen: Option<String>,
        /// How long they have played.
        played_hours: Option<f64>,
        /// The world they are in; missing if your key may not see it.
        world: Option<String>,
        /// Where they stand.
        position: Option<BlockPos>,
        /// Where they come back to life if they have a spawn point of their own, such as a bed;
        /// missing if your key may not see its world.
        spawn_point: Option<SpawnPoint>,
        /// `survival`, `creative`, `adventure` or `spectator`.
        mode: Option<String>,
        /// 20 is full, unless something has changed that.
        health: Option<f64>,
        /// 20 is full.
        food: Option<i64>,
        /// Levels of experience.
        level: Option<i64>,
        /// Whether they are an operator, who may do almost everything.
        operator: bool = false,
        /// Whether they are on the whitelist.
        whitelisted: bool = false,
        /// If they are banned: since when and why.
        ban: Option<Ban>,
        /// Blocks they have mined.
        mined_blocks: Option<u64>,
        /// What the game counts besides, such as `deaths`, `mob-kills` or `walk-blocks`. What is
        /// missing is 0.
        statistics: BTreeMap<String, u64> = BTreeMap::new(),
    }
}

pub struct Get;

/// When somebody was here, from milliseconds since 1970: only the day, unless the key sees private
/// data.
pub fn seen(call: &Call<'_>, milliseconds: i64) -> Option<String> {
    let seconds = u64::try_from(milliseconds).ok()? / 1000;
    let mut text = (seconds > 0).then(|| time::text(seconds))?;
    if !call.view.rights.sees_private() {
        text.truncate(text.find('T').unwrap_or(text.len()));
    }
    Some(text)
}

/// How a player is now, or was when they were saved.
#[derive(Default)]
struct State {
    /// The id of the world.
    world: Option<String>,
    at: Option<Vec3>,
    /// The world and the block.
    spawn: Option<(String, BlockPos)>,
    mode: Option<String>,
    health: Option<f64>,
    food: Option<i64>,
    level: Option<i64>,
    statistics: Option<Statistics>,
}

/// Of a player in the game; `None` if they are not, or leave at this moment.
fn live(call: &Call<'_>, id: &Known) -> Option<State> {
    let player = Player::new(id.id);
    let (position, info) = (player.position().ok()?, player.info().ok()?);
    let (world, uuid) = (World(position.world), id.id);
    let copied = look(call, world, move |ctx, _| {
        let player = ctx.player(uuid);
        let health = player.health()?;
        let food = player.get(prop::PLAYER_FOOD)?.as_i64();
        let level = player.get(prop::PLAYER_XP_LEVEL)?.as_i64();
        let spawn = player.respawn_point()?.map(|at| (at.dimension, at.pos));
        Ok((health, food, level, player.records()?, spawn))
    });
    let (health, food, level, records, spawn) = copied.ok()?;
    Some(State {
        world: world.dimension().ok(),
        at: Some(position.pos),
        spawn,
        mode: Some(mode(info.game_mode).to_owned()),
        health: Some(health),
        food,
        level,
        statistics: Statistics::read(&records),
    })
}

/// Of a player who is not in the game; `None` if nothing is saved.
fn saved(who: &Known) -> Result<Option<State>, Stop> {
    let data = OfflinePlayer::of(who.id).saved_data().map_err(failed)?;
    let Some(data) = data else {
        return Ok(None);
    };
    let data = Compound::from_bytes(&data).map_err(failed)?;
    let number = |name: &str| data.get(name).and_then(Nbt::as_i64);
    let at = data.get("Pos").and_then(Nbt::as_list).and_then(|at| {
        let number = |place: usize| at.get(place)?.as_f64();
        Some(Vec3 {
            x: number(0)?,
            y: number(1)?,
            z: number(2)?,
        })
    });
    let spawn = data
        .get("respawn")
        .and_then(Nbt::as_compound)
        .and_then(|spawn| {
            let world = spawn.get("dimension").and_then(Nbt::as_str)?.to_owned();
            let Some(Nbt::IntArray(at)) = spawn.get("pos") else {
                return None;
            };
            let &[x, y, z] = at.as_slice() else {
                return None;
            };
            Some((world, BlockPos { x, y, z }))
        });
    let kind = number("playerGameType").and_then(|kind| u32::try_from(kind).ok());
    // The way of the game to keep them. Where a plugin keeps the players in a database there is no
    // such file, and they are left out.
    let main = World::find("minecraft:overworld").and_then(|world| world.folder());
    let folder = server()?.join(main.map_err(failed)?).join("players/stats");
    let file = folder.join(format!("{}.json", soulkit::uuid::write(who.id.to_u128())));
    let statistics = fs::read_to_string(file).ok();
    Ok(Some(State {
        world: data
            .get("Dimension")
            .and_then(Nbt::as_str)
            .map(str::to_owned),
        at,
        spawn,
        mode: kind.map(|kind| mode(kind).to_owned()),
        health: data.get("Health").and_then(Nbt::as_f64),
        food: number("foodLevel"),
        level: number("XpLevel"),
        statistics: statistics.and_then(|text| Statistics::read(&text)),
    }))
}

impl Own for Get {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Everything about one player, also if they are offline: when they were first and last \
            seen, how long they have played, where they are, health, statistics such as deaths, and \
            whether they are banned, on the whitelist or an operator.";
        Tool::read("players.get", text).title("One player")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let who = who::here(input.player.trim());
        let who = who.ok_or_else(|| who::unknown(input.player.trim()))?;
        let live = live(call, &who);
        let online = live.is_some();
        let state = match live {
            Some(state) => Some(state),
            None => saved(&who)?,
        };
        let state = state.unwrap_or_default();
        let times = match OfflinePlayer::of(who.id).play_times() {
            Err(error) if error.code() != ErrorCode::NotFound => return Err(failed(error)),
            times => times.ok().flatten(),
        };
        // A world the key may not touch does not exist for it.
        let world = state.world.and_then(|id| find(call, Some(&id)).ok());
        let spawn_point = state.spawn.and_then(|(id, position)| {
            let (_, world) = find(call, Some(&id)).ok()?;
            Some(SpawnPoint { world, position })
        });
        let is_listed = |id: &soulkit_server::sdk::Uuid| id.to_u128() == who.id.to_u128();
        let mut hide = call.view.hide();
        let ban = access::bans()?
            .into_iter()
            .find(|ban| matches!(&ban.who, Banned::Player { id, .. } if *id == who.id.to_u128()));
        let statistics = state.statistics;
        #[allow(
            clippy::cast_precision_loss,
            reason = "nobody has played for 2^52 ticks"
        )]
        let hours = |ticks: u64| short(ticks as f64 / HOUR);
        let answer = Answer {
            uuid: soulkit::uuid::write(who.id.to_u128()),
            online,
            first_seen: times.and_then(|times| seen(call, times.first_played)),
            last_seen: times
                .filter(|_| !online)
                .and_then(|times| seen(call, times.last_seen)),
            played_hours: statistics.as_ref().map(|all| hours(all.played_ticks)),
            position: state.at.filter(|_| world.is_some()).map(at),
            world: world.map(|(_, name)| name),
            spawn_point,
            mode: state.mode,
            health: state.health.map(short),
            food: state.food,
            level: state.level,
            operator: access::is_operator(who.id),
            whitelisted: access::whitelisted()?.iter().any(is_listed),
            ban: ban.map(|ban| bans::one(ban, &mut hide)),
            mined_blocks: statistics.as_ref().map(|all| all.mined),
            statistics: statistics.map(|all| all.general).unwrap_or_default(),
            name: who.name,
        };
        Ok(answer.into())
    }
}

/// The world a player is in, if the key may touch it.
pub fn world_of(call: &Call<'_>, player: Player) -> Option<(World, String)> {
    let at = player.position().ok()?;
    let mut worlds = worlds(call).into_iter();
    worlds.find(|(world, _)| key(world.0) == key(at.world))
}
