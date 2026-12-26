//! The way back of a changed entity: the values from before.

use serde_json::{Value, json};
use soulkit_server::sdk::{BlockPos, Uuid, World, raw};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::{How, New, Undo};

use super::super::entities::Values;
use super::super::places::{at, find};
use super::super::tick::{failed, in_chunk, look};
use super::Way;

pub const WAY: Way = Way {
    kind: "changed-entity",
    check: |call, data| in_world(call, data).map(|_| None),
    back,
};

/// Taken back by giving the entity these values.
pub fn changed(world: &str, id: Uuid, before: &Values) -> How {
    How {
        kind: WAY.kind.to_owned(),
        data: json!({ "world": world, "id": soulkit::uuid::write(id.to_u128()), "values": before }),
    }
}

fn in_world(call: &Call<'_>, data: &Value) -> Result<(World, String), Stop> {
    find(call, Some(data["world"].as_str().unwrap_or_default()))
}

fn back(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let (world, name) = in_world(call, data)?;
    let broken = || Stop::Failed("The entry is broken.".to_owned());
    let id = data["id"].as_str().and_then(soulkit::uuid::read);
    let id = Uuid::from_u128(id.ok_or_else(broken)?);
    let before: Values = serde_json::from_value(data["values"].clone()).map_err(|_| broken())?;
    let wanted = before.clone();
    let seen = look(call, world, move |ctx, _| {
        if raw::entities::kind(ctx, id).is_err() {
            return Ok(None);
        }
        let at = ctx.entity(id).location()?.pos;
        Ok(Some((wanted.now(ctx, id)?, at)))
    })?;
    let (now, place) = seen.ok_or_else(|| {
        Stop::refused(
            "It is not there: dead, in another world, or nobody is near it, so it is not loaded.",
        )
    })?;
    let now = now.map_err(|missing| Stop::Refused(format!("It has no {missing} any more.")))?;
    // Where it goes is loaded for it.
    let to: BlockPos = before.to().unwrap_or_else(|| at(place));
    for at in [at(place), to] {
        call.keeps_to_area(&name, [at.x, at.y, at.z])?;
    }
    let kept = call.can_undo(New {
        about: format!("Taken back: {}", undo.new.about),
        how: changed(&name, id, &now),
        kept_bytes: None,
    })?;
    in_chunk(call, world, to, move |ctx, _| {
        before.put(ctx, world, id).map_err(failed)
    })?;
    kept.has_happened();
    Ok(None)
}
