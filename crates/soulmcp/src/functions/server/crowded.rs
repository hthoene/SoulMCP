use std::collections::{BTreeMap, HashMap};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::entities::EntityInfo;
use soulkit_server::sdk::chunk::{ChunkRead, ChunkSections};
use soulkit_server::sdk::nbt::Nbt;
use soulkit_server::sdk::{Ctx, Key, Result as SdkResult, Uuid, Vec3, World, WorldMut, raw};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::{block, find, loaded, seen};
use super::super::tick::{failed, look};
use super::super::{Own, Reply};

/// Chunks that are copied at once.
const BATCH: usize = 256;
/// Chunks of a world that are searched for block entities. More take too long for one call.
const MOST_CHUNKS: usize = 20_000;
/// Kinds told for each chunk.
const MOST_KINDS: usize = 6;

record! {
    /// Where to look.
    pub struct Input {
        /// Only this world; without it all.
        world: Option<String>,
        /// How many chunks to tell, up to 50.
        limit: u32 = 10,
    }
}

record! {
    /// A chunk with much in it.
    pub struct Spot {
        /// Its world.
        world: String,
        /// The x of its middle, in blocks.
        x: i32,
        /// The z of its middle, in blocks.
        z: i32,
        /// Entities in it: animals, monsters, items on the ground and so on.
        entities: u32,
        /// Blocks with data in it: chests, hoppers, furnaces and so on.
        block_entities: u32,
        /// The most frequent kinds of both with their numbers.
        kinds: BTreeMap<String, u32>,
    }
}

record! {
    /// Where the most is.
    pub struct Answer {
        /// Entities in all of these worlds.
        entities: u32,
        /// Blocks with data in all of these worlds.
        block_entities: u32,
        /// The fullest chunks, the first one has the most.
        chunks: Vec<Spot>,
        /// Loaded chunks whose blocks were not looked at, because there are too many.
        left_out: u32,
    }
}

pub struct Crowded;

#[derive(Default)]
struct Count {
    entities: u32,
    block_entities: u32,
    kinds: BTreeMap<String, u32>,
}

/// What is copied in a tick: where each entity is and its kind.
struct Found {
    entities: Vec<(i32, i32, Key)>,
    chunks: Vec<(i32, i32)>,
}

fn copy(ctx: &Ctx<'_>, world: &WorldMut<'_>) -> SdkResult<Found> {
    let at = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let nobody = EntityInfo {
        uuid: Uuid::NIL,
        pos: at,
        yaw: 0.0,
        pitch: 0.0,
        kind: 0,
    };
    let mut found = vec![nobody; 2048];
    let any = 0;
    let count = loop {
        let count = raw::entities::all_into(ctx, world.world().0, any, &mut found)?;
        let count = usize::try_from(count).unwrap_or(usize::MAX);
        if count <= found.len() {
            break count;
        }
        found.resize(count, nobody);
    };
    found.truncate(count);
    let chunk = |at: f64| block(at) >> 4;
    let entities = found.iter();
    let entities =
        entities.map(|one| (chunk(one.pos.x), chunk(one.pos.z), Key::from_raw(one.kind)));
    Ok(Found {
        entities: entities.collect(),
        // Without block entities there is no need to look at a single chunk.
        chunks: if world.block_entities()? > 0 {
            loaded(ctx, world.world())?
        } else {
            Vec::new()
        },
    })
}

type Counts = HashMap<(i32, i32), Count>;

fn count(call: &Call<'_>, world: World, left_out: &mut u32) -> Result<Counts, Stop> {
    let mut found = look(call, world, copy)?;
    let mut counts = Counts::new();
    let mut names: HashMap<u32, String> = HashMap::new();
    for (x, z, kind) in found.entities {
        let name = names
            .entry(kind.raw())
            .or_insert_with(|| plain(&kind.name().unwrap_or_default()));
        let count = counts.entry((x, z)).or_default();
        count.entities += 1;
        *count.kinds.entry(name.clone()).or_default() += 1;
    }
    let more = found.chunks.len().saturating_sub(MOST_CHUNKS);
    *left_out += u32::try_from(more).unwrap_or(u32::MAX);
    found.chunks.truncate(MOST_CHUNKS);
    let mut chunk = ChunkSections::new();
    for batch in found.chunks.chunks(BATCH) {
        if !call.is_wanted() {
            return Err(Stop::refused("Nobody waits for the answer any more."));
        }
        let copies = world.capture_chunks(batch).map_err(failed)?;
        for (at, copy) in batch.iter().zip(copies) {
            let what = ChunkRead::new().block_entities();
            // One that was unloaded meanwhile.
            if copy.read([], what, &mut chunk).is_err() {
                continue;
            }
            for one in chunk.block_entities().map_err(failed)? {
                let count = counts.entry(*at).or_default();
                count.block_entities += 1;
                let kind = one.get("id").and_then(Nbt::as_str).unwrap_or_default();
                *count.kinds.entry(plain(kind)).or_default() += 1;
            }
        }
    }
    Ok(counts)
}

/// Without the name space of the game.
fn plain(id: &str) -> String {
    id.strip_prefix("minecraft:").unwrap_or(id).to_owned()
}

fn most(kinds: BTreeMap<String, u32>) -> BTreeMap<String, u32> {
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    kinds.truncate(MOST_KINDS);
    kinds.into_iter().collect()
}

impl Own for Crowded {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The loaded chunks with the most entities and blocks with data, such as hoppers, \
            and what they are. If players say that it lags or stutters, farms and heaps of items that slow \
            the server down show up here.";
        Tool::read("server.crowded", text)
            .title("Crowded chunks")
            .long()
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let worlds = match &input.world {
            Some(name) => vec![find(call, Some(name))?],
            None => seen(call),
        };
        let (mut chunks, mut left_out) = (Vec::new(), 0);
        for (world, name) in worlds {
            for ((x, z), count) in count(call, world, &mut left_out)? {
                chunks.push(Spot {
                    world: name.clone(),
                    x: x * 16 + 8,
                    z: z * 16 + 8,
                    entities: count.entities,
                    block_entities: count.block_entities,
                    kinds: count.kinds,
                });
            }
        }
        let (entities, block_entities) = (
            chunks.iter().map(|spot| spot.entities).sum(),
            chunks.iter().map(|spot| spot.block_entities).sum(),
        );
        chunks.sort_by_key(|spot| {
            (
                std::cmp::Reverse(spot.entities + spot.block_entities),
                spot.x,
                spot.z,
            )
        });
        chunks.truncate(input.limit.clamp(1, 50) as usize);
        for spot in &mut chunks {
            spot.kinds = most(std::mem::take(&mut spot.kinds));
        }
        Ok(Answer {
            entities,
            block_entities,
            chunks,
            left_out,
        }
        .into())
    }
}
