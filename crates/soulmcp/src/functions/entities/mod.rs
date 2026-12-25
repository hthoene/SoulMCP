//! What moves in a world.

mod list;

use soulkit_server::sdk::abi::entities::EntityInfo;
use soulkit_server::sdk::{Ctx, Result as SdkResult, Uuid, Vec3, World, raw};

use super::Entry;

pub const GROUP: &[Entry] = &[Entry::of::<list::List>()];

/// Every entity of a world, copied in its tick.
pub fn all(ctx: &Ctx<'_>, world: World) -> SdkResult<Vec<EntityInfo>> {
    let nobody = EntityInfo {
        uuid: Uuid::NIL,
        pos: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        yaw: 0.0,
        pitch: 0.0,
        kind: 0,
    };
    let mut found = vec![nobody; 2048];
    let any = 0;
    let count = loop {
        let count = raw::entities::all_into(ctx, world.0, any, &mut found)?;
        let count = usize::try_from(count).unwrap_or(usize::MAX);
        if count <= found.len() {
            break count;
        }
        found.resize(count, nobody);
    };
    found.truncate(count);
    Ok(found)
}
