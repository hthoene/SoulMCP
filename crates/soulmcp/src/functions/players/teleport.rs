use std::thread;
use std::time::{Duration, Instant};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{BlockPos, Location, Player, Vec3, World};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::places::{find, key};
use super::super::tick::look;
use super::super::undo;
use super::super::{Own, Reply};
use super::get::world_of;
use super::who::{self, Known, listed, names};

/// How long the server may take until they are there.
const MOVING: Duration = Duration::from_secs(5);
/// Blocks they may have walked or slid meanwhile.
const NEAR: f64 = 6.0;

record! {
    /// Whom to move where: to a player, a place or a world.
    pub struct Input {
        /// Their names or UUIDs.
        players: Vec<String>,
        /// To this player.
        to_player: Option<String>,
        /// To this world: its spawn, unless there is a position. Without it they stay in theirs.
        world: Option<String>,
        /// To this place: the block their feet are in. It needs room for them; nobody looks for
        /// that.
        position: Option<BlockPos>,
    }
}

record! {
    /// Where they are now.
    pub struct Answer {
        /// Those who were moved.
        moved: Vec<String>,
        /// Those who are still where they were: another plugin has kept them there.
        not_moved: Vec<String>,
        /// Those who were not in the game.
        not_online: Vec<String>,
        /// The world they were moved to.
        world: String,
        /// The number with which undo.run brings them back to where they were.
        undo: Option<u64>,
    }
}

pub struct Teleport;

/// Where to.
enum Goal {
    Player(Known, Location),
    Place(BlockPos),
    Spawn,
}

struct Plan {
    players: Vec<Known>,
    not_online: Vec<String>,
    world: World,
    name: String,
    goal: Goal,
}

/// Where a player is and looks.
pub fn location(player: Player) -> Option<Location> {
    let at = player.position().ok()?;
    Some(Location {
        world: at.world,
        pos: at.pos,
        yaw: at.yaw,
        pitch: at.pitch,
    })
}

fn plan(call: &Call<'_>, input: &Input) -> Result<Plan, Stop> {
    let (mut players, not_online) = who::in_game(&input.players)?;
    // Whoever is in a world the key may not touch is not touched there.
    let world_of = |who: &Known| {
        world_of(call, Player::new(who.id)).ok_or_else(|| {
            Stop::Refused(format!(
                "{} is in a world your key may not touch.",
                who.name
            ))
        })
    };
    let mut worlds = Vec::new();
    for who in &players {
        worlds.push(world_of(who)?);
    }
    let ((world, name), goal) = match (&input.to_player, &input.world, input.position) {
        (Some(_), None, None) => {
            let to = input.to_player.iter().cloned().collect::<Vec<_>>();
            let (to, _) = who::in_game(&to)?;
            let to = to.into_iter().next();
            let to = to.ok_or_else(|| Stop::refused("to-player is empty."))?;
            let world = world_of(&to)?;
            let at = location(Player::new(to.id));
            let at = at.ok_or_else(|| Stop::Refused(format!("{} has just left.", to.name)))?;
            players.retain(|who| who.id.to_u128() != to.id.to_u128());
            if players.is_empty() {
                return Err(Stop::Refused(format!("{} is there already.", to.name)));
            }
            (world, Goal::Player(to, at))
        }
        (Some(_), ..) => {
            let why = "Give to-player, or a world and a position, but not both.";
            return Err(Stop::refused(why));
        }
        (None, None, None) => {
            let why = "Say where to: to-player, world or position.";
            return Err(Stop::refused(why));
        }
        (None, Some(world), None) => (find(call, Some(world))?, Goal::Spawn),
        (None, Some(world), Some(at)) => (find(call, Some(world))?, Goal::Place(at)),
        (None, None, Some(at)) => {
            let first = worlds.first().cloned();
            let first = first.filter(|(first, _)| worlds.iter().all(|(world, _)| world == first));
            let first = first.ok_or_else(|| {
                Stop::refused("These players are in several worlds: say in which the position is.")
            })?;
            (first, Goal::Place(at))
        }
    };
    if let Goal::Place(at) = goal {
        let mut heights = (0, 0);
        let info = world.info(|info| {
            let height = i32::try_from(info.height).unwrap_or_default();
            heights = (info.min_y, info.min_y + height);
        });
        info.map_err(super::super::tick::failed)?;
        // Above the world there is only air, below it whoever falls dies.
        let is_far = |at: i32| !(-29_999_984..=29_999_984).contains(&at);
        if at.y < heights.0 || at.y > heights.1 + 256 || is_far(at.x) || is_far(at.z) {
            return Err(Stop::Refused(format!(
                "{} {} {} is outside of {name}, which goes from y {} to {}.",
                at.x,
                at.y,
                at.z,
                heights.0,
                heights.1 - 1
            )));
        }
    }
    Ok(Plan {
        players,
        not_online,
        world,
        name,
        goal,
    })
}

/// Moves players and waits until they are there. Answers who has not come.
pub fn go(call: &Call<'_>, moves: &[(Known, Location)]) -> Vec<Known> {
    for (who, to) in moves {
        // Whoever has left meanwhile is found below.
        let _ = Player::new(who.id).move_to(to);
    }
    let is_there = |who: &Known, to: &Location| {
        location(Player::new(who.id)).is_some_and(|at| {
            let way = (at.pos.x - to.pos.x).hypot(at.pos.z - to.pos.z);
            key(at.world) == key(to.world) && way < NEAR
        })
    };
    let end = Instant::now() + MOVING;
    loop {
        let missing = moves.iter().filter(|(who, to)| !is_there(who, to));
        let missing: Vec<_> = missing.map(|(who, _)| who.clone()).collect();
        if missing.is_empty() || Instant::now() > end || !call.is_wanted() {
            return missing;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

impl Own for Teleport {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Teleports players to another player, to a position, or to the spawn \
            of a world. undo.run brings them back. A person has to agree if it is many.";
        Tool::change("players.teleport", text)
            .title("Teleport players")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(call, input)?;
        let to = match &plan.goal {
            Goal::Player(to, _) => to.name.clone(),
            Goal::Place(at) => format!("{} {} {} in {}", at.x, at.y, at.z, plan.name),
            Goal::Spawn => format!("the spawn of {}", plan.name),
        };
        let text = format!("Move {} to {to}.", listed(&names(&plan.players)));
        who::question(call, who::ids(&plan.players), text.into())
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(call, &input)?;
        let goal = match plan.goal {
            Goal::Player(_, at) => at,
            Goal::Spawn => look(call, plan.world, |_, world| world.spawn_point())?,
            Goal::Place(at) => Location {
                world: plan.world.0,
                pos: Vec3 {
                    x: f64::from(at.x) + 0.5,
                    y: f64::from(at.y),
                    z: f64::from(at.z) + 0.5,
                },
                yaw: 0.0,
                pitch: 0.0,
            },
        };
        let goal = Location {
            world: plan.world.0,
            ..goal
        };
        let before = plan.players.iter().filter_map(|who| {
            let at = location(Player::new(who.id))?;
            Some((who.clone(), at))
        });
        let before: Vec<_> = before.collect();
        let kept = call.can_undo(New {
            about: format!("Moved to {}: {}", plan.name, listed(&names(&plan.players))),
            how: undo::places(&before),
            kept_bytes: None,
        })?;
        // Where to look is up to whoever gives no direction.
        let to = |(who, at): (Known, Location)| match goal {
            goal if input.to_player.is_some() || input.position.is_none() => (who, goal),
            goal => (
                who,
                Location {
                    yaw: at.yaw,
                    pitch: at.pitch,
                    ..goal
                },
            ),
        };
        let moves: Vec<_> = before.into_iter().map(to).collect();
        let stayed = go(call, &moves);
        let is_moved = |who: &Known| {
            !stayed
                .iter()
                .any(|one| one.id.to_u128() == who.id.to_u128())
        };
        let moved: Vec<_> = plan
            .players
            .iter()
            .filter(|who| is_moved(who))
            .cloned()
            .collect();
        // Without anybody moved there is nothing to take back.
        let undo = (!moved.is_empty()).then(|| kept.has_happened());
        let answer = Answer {
            moved: names(&moved),
            not_moved: names(&stayed),
            not_online: plan.not_online,
            world: plan.name,
            undo,
        };
        Ok(answer.into())
    }
}
