use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{BlockPos, Player, RespawnPoint};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::places::{at as block, find, is_inside};
use super::super::tick::look;
use super::super::undo::{self, SpawnPoint as Kept};
use super::super::{Own, Reply};
use super::get::world_of;
use super::teleport::location;
use super::who::{self, Known, listed, names};

record! {
    /// Whose, and where.
    pub struct Input {
        /// Their names or UUIDs. They have to be in the game.
        players: Vec<String>,
        /// The world; without it the one they are in.
        world: Option<String>,
        /// The block their feet are in then. It needs room for them; nobody looks for that. Without
        /// it where each of them stands now.
        position: Option<BlockPos>,
        /// Take their spawn point away instead: they come back at the spawn of the world.
        clear: bool = false,
    }
}

record! {
    /// What was changed.
    pub struct Answer {
        /// Those whose spawn point is another one now.
        changed: Vec<String>,
        /// Those for whom another plugin has said no, or who have just left.
        not_changed: Vec<String>,
        /// Those who were not in the game.
        not_online: Vec<String>,
        /// The number with which undo.run gives them their old one.
        undo: Option<u64>,
    }
}

pub struct SpawnPoint;

struct Plan {
    /// Each with the new point.
    players: Vec<(Known, Option<RespawnPoint>)>,
    not_online: Vec<String>,
    /// Where it is, for people.
    place: String,
}

/// Gives a player in the game another spawn point, or none. Answers the one before.
pub fn put(
    call: &Call<'_>,
    who: &Known,
    point: Option<RespawnPoint>,
    is_wanted: impl FnOnce(Option<&RespawnPoint>) -> bool + Send + 'static,
) -> Result<Option<RespawnPoint>, Stop> {
    let (world, _) = world_of(call, Player::new(who.id)).ok_or_else(|| {
        Stop::Refused(format!(
            "{} is in a world your key may not touch.",
            who.name
        ))
    })?;
    let id = who.id;
    look(call, world, move |ctx, _| {
        let player = ctx.player(id);
        let before = player.respawn_point()?;
        if is_wanted(before.as_ref()) {
            match &point {
                Some(point) => player.set_respawn_point(point)?,
                None => player.clear_respawn_point()?,
            }
        }
        Ok(before)
    })
}

fn plan(call: &Call<'_>, input: &Input) -> Result<Plan, Stop> {
    let (there, not_online) = who::in_game(&input.players)?;
    if input.clear && (input.world.is_some() || input.position.is_some()) {
        return Err(Stop::refused("clear needs no world and no position."));
    }
    if input.world.is_some() && input.position.is_none() {
        return Err(Stop::refused("Say the position in that world, too."));
    }
    let named = input.world.as_deref().map(|name| find(call, Some(name)));
    let named = named.transpose()?;
    let mut players = Vec::new();
    for who in there {
        let own = world_of(call, Player::new(who.id)).ok_or_else(|| {
            Stop::Refused(format!(
                "{} is in a world your key may not touch.",
                who.name
            ))
        })?;
        if input.clear {
            players.push((who, None));
            continue;
        }
        let (world, _) = named.as_ref().unwrap_or(&own);
        let now = location(Player::new(who.id));
        let now = now.ok_or_else(|| Stop::Refused(format!("{} has just left.", who.name)))?;
        let pos = input.position.unwrap_or_else(|| block(now.pos));
        is_inside(*world, pos)?;
        let point = RespawnPoint {
            dimension: world.dimension().map_err(super::super::tick::failed)?,
            pos,
            yaw: now.yaw,
            pitch: 0.0,
            forced: true,
        };
        players.push((who, Some(point)));
    }
    let world = named.map_or_else(|| "their world".to_owned(), |(_, name)| name);
    let place = match input.position {
        _ if input.clear => "none of their own".to_owned(),
        Some(at) => format!("{} {} {} in {world}", at.x, at.y, at.z),
        None => "where they stand".to_owned(),
    };
    Ok(Plan {
        players,
        not_online,
        place,
    })
}

impl Plan {
    fn all(&self) -> Vec<Known> {
        self.players.iter().map(|(who, _)| who.clone()).collect()
    }
}

impl Own for SpawnPoint {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Sets where players respawn after a death, or takes that away. players.get says \
            where it is. A bed they sleep in later sets it anew.";
        Tool::change("players.spawn-point", text)
            .title("Respawn of players")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(call, input)?;
        let all = plan.all();
        let text = format!(
            "Set the spawn point of {}: {}.",
            listed(&names(&all)),
            plan.place
        );
        who::question(call, who::ids(&all), text.into())
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(call, &input)?;
        let (mut before, mut not_changed) = (Vec::new(), Vec::new());
        for (who, point) in plan.players {
            match put(call, &who, None, |_| false) {
                Ok(old) => before.push(Kept {
                    who,
                    before: old,
                    now: point,
                }),
                Err(_) => not_changed.push(who.name),
            }
        }
        let about: Vec<_> = before.iter().map(|one| one.who.name.as_str()).collect();
        let kept = call.can_undo(New {
            about: format!("Spawn point of {}: {}", listed(&about), plan.place),
            how: undo::spawn_points(&before),
            kept_bytes: None,
        })?;
        let mut changed = Vec::new();
        for one in before {
            // A plugin that says no, and a player who has left, are the same here: nothing is done.
            match put(call, &one.who, one.now, |_| true) {
                Ok(_) => changed.push(one.who.name),
                Err(_) => not_changed.push(one.who.name),
            }
        }
        let undo = (!changed.is_empty()).then(|| kept.has_happened());
        let answer = Answer {
            changed,
            not_changed,
            not_online: plan.not_online,
            undo,
        };
        Ok(answer.into())
    }
}
