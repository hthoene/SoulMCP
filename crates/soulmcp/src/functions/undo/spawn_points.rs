//! The way back of spawn points of players: each gets the one from before, as far as they are in the
//! game and have not got another one since, such as by sleeping in a bed.

use serde_json::{Value, json};
use soulkit_server::sdk::{BlockPos, RespawnPoint};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{How, Undo};

use super::super::players::{
    Known, ids as ids_of, in_game, listed, names, put_spawn_point, question,
};
use super::Way;

pub const WAY: Way = Way {
    kind: "spawn-points",
    check,
    back,
};

/// A spawn point that is about to change.
#[derive(Clone, Debug)]
pub struct SpawnPoint {
    /// Whose.
    pub who: Known,
    /// The one until now.
    pub before: Option<RespawnPoint>,
    /// The new one.
    pub now: Option<RespawnPoint>,
}

/// Taken back by setting the ones from before.
pub fn spawn_points(all: &[SpawnPoint]) -> How {
    let one = |one: &SpawnPoint| {
        json!({
            "uuid": soulkit::uuid::write(one.who.id.to_u128()),
            "name": one.who.name,
            "before": one.before.as_ref().map(written),
            "now": one.now.as_ref().map(written),
        })
    };
    How {
        kind: WAY.kind.to_owned(),
        data: all.iter().map(one).collect(),
    }
}

fn written(point: &RespawnPoint) -> Value {
    json!({
        "world": point.dimension,
        "at": [point.pos.x, point.pos.y, point.pos.z],
        "look": [point.yaw, point.pitch],
        "forced": point.forced,
    })
}

fn read(point: &Value) -> Option<RespawnPoint> {
    let at = |place: usize| i32::try_from(point["at"][place].as_i64()?).ok();
    #[allow(clippy::cast_possible_truncation, reason = "it was an f32 before")]
    let look = |place: usize| point["look"][place].as_f64().unwrap_or_default() as f32;
    Some(RespawnPoint {
        dimension: point["world"].as_str()?.to_owned(),
        pos: BlockPos {
            x: at(0)?,
            y: at(1)?,
            z: at(2)?,
        },
        yaw: look(0),
        pitch: look(1),
        forced: point["forced"].as_bool().unwrap_or(true),
    })
}

/// Whether two are at the same place.
fn is_same(one: Option<&RespawnPoint>, other: Option<&RespawnPoint>) -> bool {
    let place = |point: &RespawnPoint| {
        (
            point.dimension.clone(),
            point.pos.x,
            point.pos.y,
            point.pos.z,
        )
    };
    one.map(place) == other.map(place)
}

fn check(call: &Call<'_>, data: &Value) -> Result<Option<Question>, Stop> {
    let ids = data.as_array().into_iter().flatten();
    let ids = ids.filter_map(|one| one["uuid"].as_str());
    let there = ids.filter_map(|id| Some(in_game(&[id.to_owned()]).ok()?.0));
    let there: Vec<_> = there.flatten().collect();
    if there.is_empty() {
        return Ok(None);
    }
    let text = format!(
        "This gives {} their old spawn point.",
        listed(&names(&there))
    );
    question(call, ids_of(&there), text.into())
}

fn back(call: &Call<'_>, _: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let (mut is_done, mut left) = (false, Vec::new());
    for one in data.as_array().into_iter().flatten() {
        let text = |name: &str| one[name].as_str().unwrap_or_default().to_owned();
        let Ok((there, _)) = in_game(&[text("uuid")]) else {
            left.push(format!("{} (not in the game)", text("name")));
            continue;
        };
        let (before, now) = (read(&one["before"]), read(&one["now"]));
        for who in there {
            let ours = now.clone();
            let is_ours = move |point: Option<&RespawnPoint>| is_same(point, ours.as_ref());
            match put_spawn_point(call, &who, before.clone(), is_ours) {
                Ok(found) if is_same(found.as_ref(), now.as_ref()) => is_done = true,
                Ok(_) => left.push(format!("{} (has another one by now)", who.name)),
                Err(why) => left.push(format!("{} ({})", who.name, why.why())),
            }
        }
    }
    let left = (!left.is_empty()).then(|| format!("Not taken back: {}", listed(&left)));
    match left {
        Some(left) if !is_done => Err(Stop::Refused(left)),
        left => Ok(left),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spawn_point_is_kept_whole() {
        let point = RespawnPoint {
            dimension: "minecraft:the_nether".to_owned(),
            pos: BlockPos { x: -3, y: 70, z: 9 },
            yaw: 90.5,
            pitch: -10.0,
            forced: false,
        };
        let same = read(&written(&point)).unwrap();
        assert_eq!(same, point);
        assert!(is_same(Some(&same), Some(&point)) && !is_same(None, Some(&point)));
        assert_eq!(read(&Value::Null), None);
    }
}
