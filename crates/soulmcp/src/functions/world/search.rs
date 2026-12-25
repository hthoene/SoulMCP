use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::chunk::{ChunkRead, ChunkSections};
use soulkit_server::sdk::nbt::Compound;
use soulkit_server::sdk::{BlockPos, BlockState};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::names::meant;
use super::super::places::{find, heights, is_inside, plain};
use super::super::strangers::Quote;
use super::super::tick::failed;
use super::super::writing::{self, Written};
use super::super::{Own, Reply};
use super::area::Area;
use super::block::position;

const FURTHEST: u32 = 256;
const MOST: u32 = 100;
/// Texts of a block that are told.
const MOST_TEXTS: usize = 3;

record! {
    /// What to find, and where.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// The kind of block, such as `chest`, a word such as `sign`, or a tag such as `#beds`.
        /// Without it all blocks that hold something: chests, signs, spawners and the like.
        block: Option<String>,
        /// Only blocks with this text on them or in what they hold: on a sign, in a name or a book.
        text: Option<String>,
        /// The middle of the search.
        around: BlockPos,
        /// Blocks from the middle in each direction, up to 256.
        radius: u32 = 64,
        /// How many to tell, up to 100.
        limit: u32 = 20,
        /// Go on after this one: `next` of the answer before.
        after: Option<BlockPos>,
    }
}

record! {
    /// A block that fits.
    pub struct Found {
        /// The block.
        block: String,
        /// Where it is.
        position: BlockPos,
        /// What players have written there, at most three.
        texts: Option<Vec<Quote>>,
    }
}

record! {
    /// What was found.
    pub struct Answer {
        /// The world.
        world: String,
        /// How many blocks fit.
        total: u64,
        /// How many of each kind.
        kinds: BTreeMap<String, u64>,
        /// The nearest first.
        found: Vec<Found>,
        /// If there are more: what to give as `after` for them.
        next: Option<BlockPos>,
        /// Chunks nobody has been to yet: nothing is found there, and looking does not make them.
        missing_chunks: u32,
    }
}

pub struct Search;

/// How far a block is, and which one of those that are equally far.
type Place = (i64, [i32; 3]);

/// The nearest so many, however many there are.
struct Nearest {
    middle: BlockPos,
    after: Option<Place>,
    most: usize,
    /// Those with their state and texts, the furthest on top.
    best: BinaryHeap<One>,
    /// Whether one was left out that comes after them.
    is_more: bool,
}

struct One {
    place: Place,
    state: BlockState,
    texts: Vec<Written>,
}

impl PartialEq for One {
    fn eq(&self, other: &Self) -> bool {
        self.place == other.place
    }
}
impl Eq for One {}
impl PartialOrd for One {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for One {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.place.cmp(&other.place)
    }
}

impl Nearest {
    fn new(middle: BlockPos, after: Option<BlockPos>, most: usize) -> Self {
        let mut new = Self {
            middle,
            after: None,
            most,
            best: BinaryHeap::with_capacity(most + 1),
            is_more: false,
        };
        new.after = after.map(|at| new.place(at));
        new
    }

    fn place(&self, at: BlockPos) -> Place {
        let square = |a: i32, b: i32| (i64::from(a) - i64::from(b)).pow(2);
        let middle = self.middle;
        let far = square(at.x, middle.x) + square(at.y, middle.y) + square(at.z, middle.z);
        (far, [at.y, at.z, at.x])
    }

    fn put(&mut self, at: BlockPos, state: BlockState, texts: impl FnOnce() -> Vec<Written>) {
        let place = self.place(at);
        if self.after.is_some_and(|after| place <= after) {
            return;
        }
        if self.best.len() == self.most {
            self.is_more = true;
            if self.best.peek().is_some_and(|last| last.place < place) {
                return;
            }
            self.best.pop();
        }
        let texts = texts();
        self.best.push(One {
            place,
            state,
            texts,
        });
    }
}

/// What a state is to the search, asked once for each.
struct Kinds {
    wanted: Option<HashSet<String>>,
    known: HashMap<u32, (bool, String)>,
}

impl Kinds {
    /// Whether it is looked for, and its kind.
    fn of(&mut self, state: BlockState) -> &(bool, String) {
        self.known.entry(state.0).or_insert_with(|| {
            let text = state.text().unwrap_or_default();
            let kind = text.split('[').next().unwrap_or_default();
            let wanted = self.wanted.as_ref();
            let is_wanted = wanted.is_none_or(|wanted| wanted.contains(kind));
            (is_wanted, plain(kind))
        })
    }
}

/// The state at a place of a chunk.
fn state(chunk: &ChunkSections, at: BlockPos) -> Option<BlockState> {
    use soulkit_server::sdk::chunk::ChunkSection;
    let section = chunk.get(at.y >> 4)?;
    section.block(ChunkSection::index(at.x, at.y, at.z))
}

/// Block entities of a chunk that are in the area, and what is written on each.
fn holding(chunk: &ChunkSections, area: &Area) -> Result<Vec<(BlockPos, Compound)>, Stop> {
    let all = chunk.block_entities().map_err(failed)?.into_iter();
    let placed = all.filter_map(|one| Some((position(&one)?, one)));
    Ok(placed.filter(|(at, _)| area.has(*at)).collect())
}

impl Own for Search {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Finds what stands nearest: a kind of block, containers and others that hold something, or a \
            text on a sign, in a name or a book. Also far from all players. worlds.find finds \
            villages and biomes, entities.list animals.";
        Tool::read("world.search", text)
            .title("Find chests and signs")
            .long()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (world, _) = find(call, input.world.as_deref())?;
        is_inside(world, input.around)?;
        if !(1..=FURTHEST).contains(&input.radius) {
            let why = format!("radius has to be from 1 to {FURTHEST}.");
            return Err(Stop::Refused(why));
        }
        if let Some(block) = &input.block {
            meant("minecraft:block", block, "block")?;
        }
        if input
            .text
            .as_deref()
            .is_some_and(|text| text.trim().is_empty())
        {
            return Err(Stop::refused("text is empty."));
        }
        Ok(None)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let (low, high) = heights(world)?;
        let middle = input.around;
        let radius = i32::try_from(input.radius).unwrap_or_default();
        let side = |by: i32| BlockPos {
            x: (middle.x + by).clamp(-30_000_000, 30_000_000),
            y: (middle.y + by).clamp(low, high),
            z: (middle.z + by).clamp(-30_000_000, 30_000_000),
        };
        let area = Area::new(side(-radius), side(radius));
        let wanted = input.block.as_deref();
        let wanted = wanted.map(|block| meant("minecraft:block", block, "block"));
        let mut kinds = Kinds {
            wanted: wanted.transpose()?.map(|all| all.into_iter().collect()),
            known: HashMap::new(),
        };
        let words = input.text.as_deref();
        let words = words.map(|text| text.trim().to_lowercase());
        let is_by_kind = input.block.is_some() && words.is_none();
        let most = input.limit.clamp(1, MOST) as usize;
        let mut nearest = Nearest::new(middle, input.after, most);
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        let mut is_wanted = Vec::new();
        let what = ChunkRead::new().block_entities();
        let missing_chunks = area.read_chunks(call, world, what, |[x, z], chunk| {
            if !is_by_kind {
                for (at, entity) in holding(chunk, &area)? {
                    let Some(state) = state(chunk, at) else {
                        continue;
                    };
                    let (true, kind) = kinds.of(state) else {
                        continue;
                    };
                    let mut texts = writing::all(&entity);
                    if let Some(words) = &words {
                        texts.retain(|one| one.text.to_lowercase().contains(words));
                        if texts.is_empty() {
                            continue;
                        }
                    }
                    texts.truncate(MOST_TEXTS);
                    *counts.entry(kind.clone()).or_default() += 1;
                    nearest.put(at, state, || texts);
                }
                return Ok(());
            }
            // Read only if there is one of those blocks.
            let mut held: Option<HashMap<[i32; 3], Compound>> = None;
            for section in chunk {
                let palette = section.palette();
                is_wanted.clear();
                is_wanted.extend(palette.iter().map(|state| kinds.of(*state).0));
                if !is_wanted.contains(&true) {
                    continue;
                }
                let Some(blocks) = section.indices() else {
                    continue;
                };
                let corner = [x * 16, section.y() * 16, z * 16];
                let mut some = vec![0_u64; palette.len()];
                for (inside, place) in area.part(corner).places() {
                    let index = usize::from(blocks.get(place).copied().unwrap_or_default());
                    if is_wanted.get(index) != Some(&true) {
                        continue;
                    }
                    let Some(state) = palette.get(index) else {
                        continue;
                    };
                    if let Some(count) = some.get_mut(index) {
                        *count += 1;
                    }
                    let along = |axis: usize| {
                        let (corner, inside) = (corner.get(axis), inside.get(axis));
                        let inside = inside.and_then(|at| i32::try_from(*at).ok());
                        corner.copied().unwrap_or_default() + inside.unwrap_or_default()
                    };
                    let at = BlockPos {
                        x: along(0),
                        y: along(1),
                        z: along(2),
                    };
                    nearest.put(at, *state, || {
                        let held = held.get_or_insert_with(|| {
                            let all = holding(chunk, &area).unwrap_or_default().into_iter();
                            all.map(|(at, one)| ([at.x, at.y, at.z], one)).collect()
                        });
                        let entity = held.get(&[at.x, at.y, at.z]);
                        let mut texts = entity.map(writing::all).unwrap_or_default();
                        texts.truncate(MOST_TEXTS);
                        texts
                    });
                }
                for (state, count) in palette.iter().zip(some) {
                    if count > 0 {
                        *counts.entry(kinds.of(*state).1.clone()).or_default() += count;
                    }
                }
            }
            Ok(())
        })?;
        let is_more = nearest.is_more;
        let told = nearest.best.into_sorted_vec().into_iter().map(|one| {
            let (_, [y, z, x]) = one.place;
            let quote = |text: Written| {
                let words = words.as_deref().unwrap_or_default();
                Quote::new(call, text.on, &writing::around(&text.text, words))
            };
            let texts: Vec<_> = one.texts.into_iter().map(quote).collect();
            Found {
                block: plain(&one.state.text().unwrap_or_default()),
                position: BlockPos { x, y, z },
                texts: (!texts.is_empty()).then_some(texts),
            }
        });
        let found: Vec<_> = told.collect();
        let answer = Answer {
            world: name,
            total: counts.values().sum(),
            kinds: counts,
            next: found.last().filter(|_| is_more).map(|last| last.position),
            found,
            missing_chunks,
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_are_kept_page_by_page() {
        let at = |x: i32| BlockPos { x, y: 64, z: 0 };
        // Every block of a line, from far to near and back.
        let page = |after| {
            let mut nearest = Nearest::new(at(0), after, 3);
            for x in [9, 7, 5, 3, 1, 0, 2, 4, 6, 8, -1] {
                nearest.put(at(x), BlockState(1), Vec::new);
            }
            let is_more = nearest.is_more;
            let sorted = nearest.best.into_sorted_vec().into_iter();
            (
                sorted.map(|one| one.place.1[2]).collect::<Vec<_>>(),
                is_more,
            )
        };
        let (mut seen, mut after) = (Vec::<i32>::new(), None);
        loop {
            let (found, is_more) = page(after);
            seen.extend(&found);
            after = found.last().map(|x| at(*x));
            if !is_more {
                break;
            }
        }
        assert_eq!(seen, [0, -1, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }
}
