//! What moves in a world.

mod change;
mod get;
mod list;
mod remove;
mod spawn;

use soulkit_server::sdk::abi::entities::EntityInfo;
use soulkit_server::sdk::{BlockPos, Ctx, Result as SdkResult, Uuid, Vec3, World, raw};

use soulmcp_core::told::Stop;

use super::Entry;

pub use change::Values;

pub const GROUP: &[Entry] = &[
    Entry::of::<change::Change>(),
    Entry::of::<get::Get>(),
    Entry::of::<list::List>(),
    Entry::of::<remove::Remove>(),
    Entry::of::<spawn::Spawn>(),
];

/// The kind that belongs to the functions for players.
const PLAYER: &str = "minecraft:player";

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

/// Whether an entity is at most so far from the middle of a block.
fn within(one: &EntityInfo, around: BlockPos, radius: f64) -> bool {
    let way = |at: f64, middle: i32| (at - f64::from(middle) - 0.5).powi(2);
    let far = way(one.pos.x, around.x) + way(one.pos.y, around.y) + way(one.pos.z, around.z);
    far <= radius * radius
}

/// The block an entity is in.
fn place(one: &EntityInfo) -> [i32; 3] {
    [one.pos.x, one.pos.y, one.pos.z].map(super::places::block)
}

/// The id of an entity as agents write it.
fn id_of(text: &str) -> Result<Uuid, Stop> {
    let id = soulkit::uuid::read(text.trim()).map(Uuid::from_u128);
    id.ok_or_else(|| {
        Stop::Refused(format!(
            "{text} is no id of an entity. entities.list tells them."
        ))
    })
}

fn no_such(id: &str, world: &str) -> Stop {
    Stop::Refused(format!(
        "There is no entity {id} in the loaded chunks of {world}. It may be gone, in another world, or nobody is \
         near it."
    ))
}
