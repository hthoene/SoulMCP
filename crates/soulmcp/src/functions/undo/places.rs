//! The way back of players who were moved: each to where they were, as far as they are in the game.

use serde_json::{Value, json};
use soulkit_server::sdk::{Location, Vec3, World};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{How, Undo};

use super::super::places::find;
use super::super::players::{Known, go, ids as ids_of, in_game, listed, names, question};
use super::Way;

pub const WAY: Way = Way {
    kind: "places",
    check,
    back,
};

/// Taken back by moving them to where they are now.
pub fn places(players: &[(Known, Location)]) -> How {
    let place = |(who, at): &(Known, Location)| {
        json!({
            "uuid": soulkit::uuid::write(who.id.to_u128()),
            "name": who.name,
            "world": World(at.world).dimension().unwrap_or_default(),
            "at": [at.pos.x, at.pos.y, at.pos.z],
            "look": [at.yaw, at.pitch],
        })
    };
    How {
        kind: WAY.kind.to_owned(),
        data: players.iter().map(place).collect(),
    }
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_default()
}

#[allow(clippy::cast_possible_truncation, reason = "it was an f32 before")]
fn angle(value: &Value) -> f32 {
    number(value) as f32
}

/// Whom it moves, who count as when they were moved there. Each world is looked at in [`back`], before
/// anybody is moved.
fn check(call: &Call<'_>, data: &Value) -> Result<Option<Question>, Stop> {
    let ids = data.as_array().into_iter().flatten();
    let ids = ids.filter_map(|one| one["uuid"].as_str());
    let there = ids.filter_map(|id| Some(in_game(&[id.to_owned()]).ok()?.0));
    let there: Vec<_> = there.flatten().collect();
    if there.is_empty() {
        return Ok(None);
    }
    let text = format!("This moves {}.", listed(&names(&there)));
    question(call, ids_of(&there), text.into())
}

fn back(call: &Call<'_>, _: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let (mut moves, mut left) = (Vec::new(), Vec::new());
    for one in data.as_array().into_iter().flatten() {
        let text = |name: &str| one[name].as_str().unwrap_or_default().to_owned();
        let Ok((there, _)) = in_game(&[text("uuid")]) else {
            left.push(text("name"));
            continue;
        };
        // A world that is gone, or that the key may not touch any more.
        let (world, _) = find(call, Some(&text("world")))?;
        let to = Location {
            world: world.0,
            pos: Vec3 {
                x: number(&one["at"][0]),
                y: number(&one["at"][1]),
                z: number(&one["at"][2]),
            },
            yaw: angle(&one["look"][0]),
            pitch: angle(&one["look"][1]),
        };
        moves.extend(there.into_iter().map(|who| (who, to)));
    }
    if moves.is_empty() {
        return Err(Stop::Refused(format!(
            "{} is not in the game. Nobody can be moved who is not.",
            listed(&left)
        )));
    }
    let stayed = go(call, &moves);
    if stayed.len() == moves.len() {
        return Err(Stop::Refused(format!(
            "Another plugin has kept {} where they are.",
            listed(&names(&stayed))
        )));
    }
    left.extend(names(&stayed));
    Ok((!left.is_empty()).then(|| format!("Not moved back: {}", listed(&left))))
}
