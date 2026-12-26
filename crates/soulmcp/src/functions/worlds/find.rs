use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{BlockPos, ErrorCode, Key, World, registry_entries};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::names::{FITS, fitting};
use super::super::places::{at as block, find, is_inside, plain};
use super::super::tick::{failed, look};
use super::super::{Own, Reply};

const STRUCTURE: &str = "minecraft:worldgen/structure";
const BIOME: &str = "minecraft:worldgen/biome";
/// How far it looks: for a structure as many times as far as two of its kind are from one another,
/// for a biome in blocks. More the server does not take.
const STEPS: i32 = 100;
const BLOCKS: i32 = 6400;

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

/// How far a place is, squared and without the height.
fn far(from: BlockPos, to: BlockPos) -> i64 {
    let along = |a: i32, b: i32| (i64::from(a) - i64::from(b)).pow(2);
    along(from.x, to.x) + along(from.z, to.z)
}

/// The nearest one, or nothing. The world ticks on meanwhile.
fn nearest(
    world: World,
    is_structure: bool,
    names: &[&str],
    from: BlockPos,
) -> Result<Option<Hit>, Stop> {
    let hit = if is_structure {
        world.locate_structure(from, names, STEPS)
    } else {
        world.locate_biome(from, names, BLOCKS)
    };
    match hit {
        Ok(hit) => Ok(Some(hit)),
        Err(error) if error.code() == ErrorCode::NotFound => Ok(None),
        Err(error) => Err(failed(error)),
    }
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
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let hit = nearest(world, is_structure, &names, from)?;
        let Some((position, found)) = hit else {
            let what = input.what.trim();
            let why = "It may not be in this kind of world, or the world makes no structures.";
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
