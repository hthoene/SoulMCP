use std::sync::Arc;
use std::time::{Duration, Instant};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{BlockPos, ErrorCode, Key, World, raw, registry_entries};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::names::{FITS, fitting};
use super::super::places::{at as block, find, is_inside, plain};
use super::super::tick::look;
use super::super::{Own, Reply};

const STRUCTURE: &str = "minecraft:worldgen/structure";
const BIOME: &str = "minecraft:worldgen/biome";
/// How far each step goes for a structure: as many times as far as two of its kind are from one
/// another. A step begins anew, so each goes twice as far as the one before. The first one looks
/// at one place only.
const STEPS: [i32; 9] = [0, 1, 2, 4, 8, 16, 32, 64, 100];
/// A step that has taken longer is the last one: the next would take four times as long, and the
/// world stands still meanwhile.
const LONGEST: Duration = Duration::from_millis(20);
/// Biomes are looked for in tiles, some in each tick. Blocks from the middle of a tile to its edge,
/// blocks between two samples in it, and tiles in each direction: 6,400 blocks.
const TILE: i32 = 192;
const SAMPLE: i32 = 32;
const TILES: i32 = 15;
/// As far as worlds go.
const EDGE: i32 = 30_000_000;

type Hit = (BlockPos, Key);

record! {
    /// What to find.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// The structure or biome, such as `village`, `plains village`, `stronghold` or
        /// `cherry grove`.
        what: String,
        /// Where to look from; without it the spawn.
        from: Option<BlockPos>,
    }
}

record! {
    /// The nearest one.
    pub struct Answer {
        /// The world.
        world: String,
        /// `structure` or `biome`.
        kind: String,
        /// Which one it is.
        found: String,
        /// Where. The height of a structure is not known.
        position: BlockPos,
        /// How many blocks away, without the height.
        distance: u32,
    }
}

pub struct Find;

/// What a name means: whether it is a structure, and all that fit.
fn meant(what: &str) -> Result<(bool, Vec<String>), Stop> {
    for fit in FITS {
        for registry in [STRUCTURE, BIOME] {
            let found = fitting(registry, what, fit)?;
            if !found.is_empty() {
                return Ok((registry == STRUCTURE, found));
            }
        }
    }
    let all = registry_entries(STRUCTURE).unwrap_or_default();
    let all: Vec<_> = all.iter().map(|id| plain(id)).collect();
    Err(Stop::Refused(format!(
        "There is no structure and no biome {what}. The structures are: {}. game.lookup finds biomes.",
        all.join(", ")
    )))
}

/// What was found, or nothing.
fn found(hit: soulkit_server::sdk::Result<Hit>) -> soulkit_server::sdk::Result<Option<Hit>> {
    match hit {
        Ok(hit) => Ok(Some(hit)),
        Err(error) if error.code() == ErrorCode::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The nearest structure, and whether all was searched. Its search cannot be divided: nobody tells
/// how far those of a kind are from one another.
fn structure(
    call: &Call<'_>,
    world: World,
    names: &str,
    from: BlockPos,
) -> Result<(Option<Hit>, bool), Stop> {
    for radius in STEPS {
        call.go_on()?;
        let names = names.to_owned();
        let (hit, took) = look(call, world, move |ctx, world| {
            let start = Instant::now();
            let world = world.world().0;
            let hit = raw::worlds::locate_structure(ctx, world, from, &names, radius, false);
            let hit = found(hit.map(|hit| (hit.pos, Key::from_raw(hit.structure))))?;
            Ok((hit, start.elapsed()))
        })?;
        if hit.is_some() || took > LONGEST && (1..100).contains(&radius) {
            return Ok((hit, false));
        }
    }
    Ok((None, true))
}

/// How far a place is, squared and without the height.
fn far(from: BlockPos, to: BlockPos) -> i64 {
    let along = |a: i32, b: i32| (i64::from(a) - i64::from(b)).pow(2);
    along(from.x, to.x) + along(from.z, to.z)
}

/// The tiles around a place as x and z of their middles from there, each with how far its nearest
/// block is, squared; the nearest first.
fn tiles() -> Vec<(i64, i32, i32)> {
    let near = |tile: i32| i64::from((tile.abs() * (2 * TILE + SAMPLE) - TILE).max(0)).pow(2);
    let all = (-TILES..=TILES).flat_map(|x| (-TILES..=TILES).map(move |z| (x, z)));
    let middle = |tile: i32| tile * (2 * TILE + SAMPLE);
    let all = all.map(|(x, z)| (near(x) + near(z), middle(x), middle(z)));
    let mut all: Vec<_> = all.collect();
    all.sort_unstable();
    all
}

/// The nearest biome. Each tick has as many tiles as fit into what agents may take of it.
fn biome(call: &Call<'_>, world: World, names: &str, from: BlockPos) -> Result<Option<Hit>, Stop> {
    let share = Duration::from_millis(call.settings().limits.tick_ms.max(1).into());
    let tiles = Arc::new(tiles());
    let (mut next, mut best) = (0, None);
    while next < tiles.len() {
        call.go_on()?;
        #[allow(clippy::cast_precision_loss, reason = "less than a thousand")]
        call.is_at(Some(next as f64 / tiles.len() as f64), "searching");
        let (tiles, names) = (Arc::clone(&tiles), names.to_owned());
        (next, best) = look(call, world, move |_, world| {
            let start = Instant::now();
            let names: Vec<_> = names.split(' ').collect();
            let (mut next, mut best): (usize, Option<Hit>) = (next, best);
            while let Some((near, x, z)) = tiles.get(next).copied() {
                if best.is_some_and(|(at, _)| far(from, at) <= near) {
                    next = tiles.len();
                    break;
                }
                let middle = BlockPos {
                    x: from.x.saturating_add(x),
                    y: from.y,
                    z: from.z.saturating_add(z),
                };
                next += 1;
                if middle.x.abs().max(middle.z.abs()) > EDGE {
                    continue;
                }
                if let Some(hit) = found(world.locate_biome(middle, &names, TILE))?
                    && best.is_none_or(|(at, _)| far(from, hit.0) < far(from, at))
                {
                    best = Some(hit);
                }
                if start.elapsed() >= share {
                    break;
                }
            }
            Ok((next, best))
        })?;
    }
    Ok(best)
}

impl Own for Find {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Where the nearest structure is, such as a village, stronghold or temple, or \
            the nearest biome. Also in terrain nobody has been to, without generating it. \
            world.search finds blocks, chests and signs.";
        Tool::read("worlds.find", text)
            .title("Find a structure or biome")
            .long()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (world, _) = find(call, input.world.as_deref())?;
        if let Some(from) = input.from {
            is_inside(world, from)?;
        }
        meant(&input.what)?;
        Ok(None)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let (is_structure, names) = meant(&input.what)?;
        let from = match input.from {
            Some(from) => from,
            None => block(look(call, world, |_, world| world.spawn_point())?.pos),
        };
        let names = names.join(" ");
        let (hit, has_seen_all) = if is_structure {
            structure(call, world, &names, from)?
        } else {
            (biome(call, world, &names, from)?, true)
        };
        let Some((position, found)) = hit else {
            let what = input.what.trim();
            let why = if has_seen_all {
                "It may not be in this kind of world, or the world makes no structures."
            } else {
                "Searching further would hold up the server; look again from another place."
            };
            return Err(Stop::Refused(format!(
                "There is no {what} near {} {} {} in {name}. {why}",
                from.x, from.y, from.z
            )));
        };
        let answer = Answer {
            world: name,
            kind: if is_structure { "structure" } else { "biome" }.to_owned(),
            found: plain(&found.name().unwrap_or_default()),
            position,
            distance: u32::try_from(far(from, position).isqrt()).unwrap_or(u32::MAX),
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_touch_and_the_nearest_come_first() {
        let tiles = tiles();
        assert_eq!(tiles.first(), Some(&(0, 0, 0)));
        assert!(tiles.is_sorted_by_key(|tile| tile.0));
        // The samples of neighbours are as far from one another as those within one.
        let step = usize::try_from(SAMPLE).unwrap();
        let mut samples: Vec<_> = tiles
            .iter()
            .filter(|(_, _, z)| *z == 0)
            .flat_map(|(_, x, _)| (x - TILE..=x + TILE).step_by(step))
            .collect();
        samples.sort_unstable();
        assert!(samples.windows(2).all(|two| two[1] - two[0] == SAMPLE));
        assert!(samples.last().is_some_and(|last| *last >= 6400));
    }
}
