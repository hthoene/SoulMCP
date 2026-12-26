//! The worlds an agent may see, by the names server owners use.

use std::collections::BTreeMap;

use soulkit_server::sdk::abi::worlds::world_flag;
use soulkit_server::sdk::raw;
use soulkit_server::sdk::{BlockPos, Ctx, Player, Result, Vec3, World, WorldHandle};
use soulkit_server::worlds;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::world::Area;

/// Whether a world is loaded. The server also knows those that were until now, or will be.
pub fn is_loaded(world: World) -> bool {
    let mut flags = 0;
    // A handle from before the world was unloaded is an error.
    let known = world.info(|info| flags = info.flags);
    known.is_ok() && flags & world_flag::LOADED != 0
}

/// Whether the server may still write into the folder of the world with this id. It does so for a
/// while after the world is no longer loaded.
pub fn is_in_use(id: &str) -> bool {
    World::find(id).is_ok()
}

/// All loaded worlds a key may touch, the main world first.
pub fn seen(call: &Call<'_>) -> Vec<(World, String)> {
    let all = World::all().unwrap_or_default().into_iter();
    let all = all.filter(|world| is_loaded(*world));
    let named = all.filter_map(|world| Some((world, worlds::usual_name(world)?)));
    named
        .filter(|(_, name)| call.view.rights.may_touch(name))
        .collect()
}

/// The world with this name, or the first one. One that the key may not touch does not exist.
pub fn find(call: &Call<'_>, name: Option<&str>) -> std::result::Result<(World, String), Stop> {
    let seen = seen(call);
    let found = seen.iter().find(|(world, own)| {
        let is_it = |name: &str| own == name || world.dimension().is_ok_and(|id| id == name);
        name.is_none_or(is_it)
    });
    found.cloned().ok_or_else(|| {
        let names: Vec<_> = seen.into_iter().map(|(_, name)| name).collect();
        Stop::Refused(match name {
            Some(name) => format!("There is no world {name}. There is: {}.", names.join(", ")),
            None => "Your key may see no world.".to_owned(),
        })
    })
}

/// The lowest and the highest y of a world.
pub fn heights(world: World) -> std::result::Result<(i32, i32), Stop> {
    let mut heights = (0, 0);
    let info = world.info(|info| {
        let height = i32::try_from(info.height).unwrap_or_default();
        heights = (info.min_y, info.min_y + height - 1);
    });
    info.map_err(super::tick::failed)?;
    Ok(heights)
}

/// Whether two positions are the same.
pub fn is_same(one: BlockPos, other: BlockPos) -> bool {
    (one.x, one.y, one.z) == (other.x, other.y, other.z)
}

/// Refuses a place outside of a world.
pub fn is_inside(world: World, at: BlockPos) -> std::result::Result<(), Stop> {
    Area::new(at, at).is_in(world)
}

/// How many players each world has.
pub fn players() -> BTreeMap<WorldKey, u32> {
    let mut counts = BTreeMap::new();
    for player in Player::positions().unwrap_or_default() {
        *counts.entry(key(player.world)).or_default() += 1;
    }
    counts
}

/// A world as a key of a map.
pub type WorldKey = (u32, u32);

/// A world as a key of a map.
pub fn key(world: WorldHandle) -> WorldKey {
    (world.index, world.generation)
}

/// The chunks that are loaded.
pub fn loaded(ctx: &Ctx<'_>, world: World) -> Result<Vec<(i32, i32)>> {
    let mut chunks = Vec::new();
    raw::chunks::loaded(ctx, world.0, &mut |chunk| {
        chunks.push(unpacked(*chunk));
    })?;
    Ok(chunks)
}

/// The two halves of a number, x below z.
#[allow(clippy::cast_possible_truncation, reason = "a half is what is wanted")]
const fn unpacked(chunk: i64) -> (i32, i32) {
    (chunk as i32, (chunk >> 32) as i32)
}

/// The number of a block without its fraction.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast to a smaller number stops at its limits"
)]
pub fn block(at: f64) -> i32 {
    at.floor() as i32
}

/// The block a position is in, as answers have it.
pub fn at(at: Vec3) -> BlockPos {
    BlockPos {
        x: block(at.x),
        y: block(at.y),
        z: block(at.z),
    }
}

/// Without the name space of the game.
pub fn plain(id: &str) -> String {
    id.strip_prefix("minecraft:").unwrap_or(id).to_owned()
}

/// A number with one digit behind the point: more tell an agent nothing and cost words.
pub fn short(number: f64) -> f64 {
    (number * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunk_comes_out_of_its_number() {
        assert_eq!(unpacked(0), (0, 0));
        assert_eq!(unpacked(-1), (-1, -1));
        assert_eq!(unpacked((5 << 32) | 0xffff_fffe), (-2, 5));
    }
}
