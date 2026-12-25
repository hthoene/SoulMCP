use std::collections::BTreeMap;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::chunk::{BiomeDetail, Biomes, ChunkRead, ChunkSection, ChunkSections};
use soulkit_server::sdk::nbt::{Compound, Nbt};
use soulkit_server::sdk::{BlockPos, registry_entries};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::places::{find, is_inside, is_same, plain};
use super::super::strangers::Quote;
use super::super::tick::failed;
use super::super::writing;
use super::super::{Own, Reply};
use super::area::Area;

/// Texts of one block that are told.
const MOST_TEXTS: usize = 30;

record! {
    /// Which block.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// Where it is.
        position: BlockPos,
    }
}

record! {
    /// Items in a slot.
    pub struct Stack {
        /// The slot, from 0.
        slot: Option<i64>,
        /// The item.
        item: String,
        /// How many.
        count: i64,
        /// The name somebody has given it.
        name: Option<Quote>,
        /// What is in it, such as a shulker box: how many of each item.
        holds: Option<BTreeMap<String, i64>>,
    }
}

record! {
    /// The block.
    pub struct Answer {
        /// The world.
        world: String,
        /// Where it is.
        position: BlockPos,
        /// The block with its properties, such as `oak_stairs[facing=north,half=bottom]`.
        block: String,
        /// The biome.
        biome: Option<String>,
        /// What players have written on it or in what it holds: signs, names, books.
        texts: Vec<Quote>,
        /// Texts that are too many to tell.
        more_texts: u32,
        /// What it holds, such as a chest.
        items: Option<Vec<Stack>>,
        /// What appears at a spawner.
        spawns: Option<String>,
    }
}

pub struct Block;

/// Where a block entity is.
pub fn position(entity: &Compound) -> Option<BlockPos> {
    let part = |name| i32::try_from(entity.get(name)?.as_i64()?).ok();
    Some(BlockPos {
        x: part("x")?,
        y: part("y")?,
        z: part("z")?,
    })
}

/// The place of a block in its section, and that of its biome.
fn places(at: BlockPos) -> (usize, usize) {
    let part = |at: i32, size: i32| usize::try_from(at.rem_euclid(16) / size).unwrap_or_default();
    let biome = (part(at.y, 4) * 4 + part(at.z, 4)) * 4 + part(at.x, 4);
    (ChunkSection::index(at.x, at.y, at.z), biome)
}

/// An item with what is written on it and how much is in it.
pub fn stack(call: &Call<'_>, item: &Compound) -> Option<Stack> {
    let number = |name| item.get(name).and_then(Nbt::as_i64);
    let mut holds = BTreeMap::new();
    for one in writing::inside(item) {
        let kind = plain(one.get("id")?.as_str()?);
        let count = one.get("count").and_then(Nbt::as_i64).unwrap_or(1);
        *holds.entry(kind).or_default() += count;
    }
    Some(Stack {
        slot: number("Slot"),
        item: plain(item.get("id")?.as_str()?),
        count: number("count").unwrap_or(1),
        name: writing::name(item).map(|name| Quote::new(call, "name of an item", &name)),
        holds: (!holds.is_empty()).then_some(holds),
    })
}

/// What a spawner makes.
fn spawns(entity: &Compound) -> Option<String> {
    let next = entity.get("SpawnData")?.as_compound()?;
    let kind = next.get("entity")?.as_compound()?.get("id")?;
    Some(plain(kind.as_str()?))
}

impl Own for Block {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "One block in full: its properties, the text of a sign, the items in a chest, the book on a \
            lectern, its biome. world.blocks tells many.";
        Tool::read("world.block", text).title("Look at a block")
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (world, _) = find(call, input.world.as_deref())?;
        is_inside(world, input.position)?;
        Ok(None)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let at = input.position;
        let what = ChunkRead::new().biomes(BiomeDetail::Cells).block_entities();
        let (place, cell) = places(at);
        let mut seen = None;
        Area::new(at, at).read_chunks(call, world, what, |_, chunk: &ChunkSections| {
            let section = chunk.iter().next();
            let block = section.and_then(|section| section.block(place));
            let biome = match section.and_then(ChunkSection::biomes) {
                Some(Biomes::Cells(cells)) => cells.get(cell).copied(),
                _ => None,
            };
            let entities = chunk.block_entities().map_err(failed)?;
            let entity = entities
                .into_iter()
                .find(|one| position(one).is_some_and(|own| is_same(own, at)));
            seen = block.map(|block| (block, biome, entity));
            Ok(())
        })?;
        let (block, biome, entity) = seen.ok_or_else(|| {
            Stop::refused("Nobody has been there yet: the world has no blocks at this place.")
        })?;
        // Its number is its place among the names.
        let biome = biome.and_then(|biome| {
            let names = registry_entries("minecraft:worldgen/biome").ok()?;
            names.into_iter().nth(usize::try_from(biome).ok()?)
        });
        let entity = entity.unwrap_or_default();
        let written = writing::all(&entity);
        let more = written.len().saturating_sub(MOST_TEXTS);
        let quote = |one: writing::Written| Quote::new(call, one.on, &one.text);
        let items = writing::items(&entity).into_iter();
        let items: Vec<_> = items.filter_map(|item| stack(call, item)).collect();
        let answer = Answer {
            world: name,
            position: at,
            block: plain(&block.text().map_err(failed)?),
            biome: biome.map(|biome| plain(&biome)),
            texts: written.into_iter().take(MOST_TEXTS).map(quote).collect(),
            more_texts: u32::try_from(more).unwrap_or(u32::MAX),
            items: (!items.is_empty() || entity.get("Items").is_some()).then_some(items),
            spawns: spawns(&entity),
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_found_in_its_section() {
        let at = |x, y, z| places(BlockPos { x, y, z });
        assert_eq!(at(0, 0, 0), (0, 0));
        assert_eq!(at(-1, -1, -1), (4095, 63));
        assert_eq!(at(17, 36, -12), ((4 << 8) | (4 << 4) | 1, (4 + 1) * 4));
    }
}
