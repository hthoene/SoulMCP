use std::collections::{HashMap, HashSet};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::data::block_state_flag;
use soulkit_server::sdk::abi::worlds::environment;
use soulkit_server::sdk::{BlockPos, BlockState, Key, World, raw, tag_entries};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::places::find;
use super::super::tick::failed;
use super::super::{Own, Reply};
use super::area::Area;
use super::map::BELOW_THE_ROOF;

const LONGEST: u64 = 256;
/// Heights in a row or a column of the answer.
const MOST_CELLS: usize = 32;
/// Flat places that are named.
const MOST_PLACES: usize = 3;
/// What water looks like, for the game too: plants that only grow in it are full of it.
const LIQUIDS: [&str; 7] = [
    "minecraft:water",
    "minecraft:lava",
    "minecraft:bubble_column",
    "minecraft:kelp",
    "minecraft:kelp_plant",
    "minecraft:seagrass",
    "minecraft:tall_seagrass",
];

record! {
    /// Which ground.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// One corner; its y does not matter.
        from: BlockPos,
        /// The opposite corner, at most 256 blocks away in each direction.
        to: BlockPos,
        /// How long and wide a flat place shall be, 4 to 64 blocks.
        building: u32 = 16,
        /// Only what is at this height or lower, to look below a roof.
        below: Option<i32>,
    }
}

record! {
    /// A place without water where the ground is flat.
    pub struct Flat {
        /// Its northwestern corner with the lowest ground.
        from: BlockPos,
        /// Its southeastern corner with the highest ground.
        to: BlockPos,
        /// Blocks between the lowest and the highest ground.
        difference: u32,
    }
}

record! {
    /// The ground.
    pub struct Answer {
        /// The world.
        world: String,
        /// The x of the first height in a row.
        west: i32,
        /// The z of the first row.
        north: i32,
        /// Blocks between two heights, and between two rows.
        step: u32,
        /// The highest solid block, without trees; rows from north to south. `62~5` is water or lava
        /// up to 62 that is 5 deep, `?` a place without ground or where nobody has been yet.
        heights: Vec<String>,
        /// How far the ground rises or falls from each height to the next ones. Missing where that is one block.
        slopes: Option<Vec<String>>,
        /// The lowest ground.
        lowest: Option<i32>,
        /// The highest ground.
        highest: Option<i32>,
        /// How much of the area is under water or lava, from 0 to 1.
        water: f64,
        /// The flattest places of the size of `building`, the best first.
        flattest: Vec<Flat>,
        /// Chunks nobody has been to yet.
        missing_chunks: u32,
    }
}

pub struct Heights;

/// What a block is for somebody who looks for ground.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Nothing,
    Liquid,
    Ground,
}

/// A column: its ground, and the surface of water above that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Column {
    ground: Option<i32>,
    water: Option<i32>,
}

/// The columns of an area, row by row from the north.
struct Ground {
    width: usize,
    columns: Vec<Column>,
}

impl Ground {
    fn depth(&self) -> usize {
        self.columns.len() / self.width.max(1)
    }

    /// Columns of a rectangle that begins at x, z.
    fn part(&self, (x, z): (usize, usize), side: usize) -> impl Iterator<Item = Column> + '_ {
        let rows = self.columns.chunks(self.width).skip(z).take(side);
        rows.flat_map(move |row| row.iter().skip(x).take(side).copied())
    }

    /// The lowest and the highest ground of a part; nothing if some of it has none, or water.
    fn dry(&self, at: (usize, usize), side: usize) -> Option<(i32, i32)> {
        let mut both = (i32::MAX, i32::MIN);
        for column in self.part(at, side) {
            let ground = column.ground.filter(|_| column.water.is_none())?;
            both = (both.0.min(ground), both.1.max(ground));
        }
        Some(both)
    }

    /// The flattest places, which do not touch one another: where they begin, and their ground.
    fn flattest(&self, side: usize) -> Vec<((usize, usize), (i32, i32))> {
        let (Some(right), Some(down)) =
            (self.width.checked_sub(side), self.depth().checked_sub(side))
        else {
            return Vec::new();
        };
        let step = (side / 4).max(1);
        let places = (0..=down).step_by(step);
        let places = places.flat_map(|z| (0..=right).step_by(step).map(move |x| (x, z)));
        let mut places: Vec<_> = places
            .filter_map(|at| Some((at, self.dry(at, side)?)))
            .collect();
        places.sort_by_key(|(_, (lowest, highest))| highest - lowest);
        let mut best = Vec::<((usize, usize), (i32, i32))>::new();
        for place in places {
            let is_apart = |(at, _): &((usize, usize), _)| {
                at.0.abs_diff(place.0.0) >= side || at.1.abs_diff(place.0.1) >= side
            };
            if best.len() < MOST_PLACES && best.iter().all(is_apart) {
                best.push(place);
            }
        }
        best
    }
}

impl Own for Heights {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The height of the ground in an area as a grid, with slope and water, and its \
            flattest places: where can one build a house?";
        Tool::read("world.heights", text)
            .title("Heights of the ground")
            .long()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        find(call, input.world.as_deref())?;
        let [width, _, depth] = Area::new(input.from, input.to).size();
        if width.max(depth) > LONGEST {
            return Err(Stop::Refused(format!(
                "The area is {width} x {depth} blocks, and at most {LONGEST} x {LONGEST} are \
                 possible."
            )));
        }
        if !(4..=64).contains(&input.building) {
            return Err(Stop::refused("building goes from 4 to 64."));
        }
        Ok(None)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let (mut heights, mut has_roof) = ((0, 0), false);
        let info = world.info(|info| {
            let height = i32::try_from(info.height).unwrap_or_default();
            heights = (info.min_y, info.min_y + height - 1);
            has_roof = info.environment == environment::NETHER;
        });
        info.map_err(failed)?;
        let below = input
            .below
            .unwrap_or(if has_roof { BELOW_THE_ROOF } else { i32::MAX });
        let mut area = Area::new(input.from, input.to);
        area.from[1] = heights.0;
        area.to[1] = heights.1.min(below).max(heights.0);
        area.is_in(world)?;
        let (ground, missing_chunks) = read(call, world, area)?;

        let step = ground.width.max(ground.depth()).div_ceil(MOST_CELLS);
        let ([west, _, north], columns) = (area.from, &ground.columns);
        let at = |place: usize| i32::try_from(place).unwrap_or_default();
        let flattest = ground.flattest(input.building as usize).into_iter();
        let flattest = flattest.map(|((x, z), (lowest, highest))| Flat {
            from: BlockPos {
                x: west + at(x),
                y: lowest,
                z: north + at(z),
            },
            to: BlockPos {
                x: west + at(x) + input.building.cast_signed() - 1,
                y: highest,
                z: north + at(z) + input.building.cast_signed() - 1,
            },
            difference: highest.abs_diff(lowest),
        });
        let wet = columns
            .iter()
            .filter(|column| column.water.is_some())
            .count();
        #[allow(clippy::cast_precision_loss, reason = "there are few of them")]
        let water = (wet as f64 / columns.len() as f64 * 100.0).round() / 100.0;
        let answer = Answer {
            world: name,
            west,
            north,
            step: u32::try_from(step).unwrap_or(u32::MAX),
            heights: grid(&ground, step, 1, |cell| {
                let column = cell.first().copied().unwrap_or_default();
                match (column.ground, column.water) {
                    (None, _) => "?".to_owned(),
                    (Some(ground), None) => ground.to_string(),
                    (Some(ground), Some(water)) => format!("{water}~{}", water - ground),
                }
            }),
            slopes: (step > 1).then(|| grid(&ground, step, step + 1, slope)),
            lowest: columns.iter().filter_map(|column| column.ground).min(),
            highest: columns.iter().filter_map(|column| column.ground).max(),
            water,
            flattest: flattest.collect(),
            missing_chunks,
        };
        Ok(answer.into())
    }
}

/// A text for each part of the area with sides of `side`, one every `step` blocks, in rows.
fn grid(
    ground: &Ground,
    step: usize,
    side: usize,
    tell: impl Fn(&[Column]) -> String,
) -> Vec<String> {
    let rows = (0..ground.depth()).step_by(step);
    let row = |z| {
        let cells = (0..ground.width).step_by(step);
        let cells = cells.map(|x| tell(&ground.part((x, z), side).collect::<Vec<_>>()));
        cells.collect::<Vec<_>>().join(" ")
    };
    rows.map(row).collect()
}

fn slope(cell: &[Column]) -> String {
    let heights = || cell.iter().filter_map(|column| column.ground);
    match (heights().min(), heights().max()) {
        (Some(lowest), Some(highest)) => (highest - lowest).to_string(),
        _ => "?".to_owned(),
    }
}

fn read(call: &Call<'_>, world: World, area: Area) -> Result<(Ground, u32), Stop> {
    let [width, _, depth] = area.size().map(|size| usize::try_from(size).unwrap_or(0));
    let mut ground = Ground {
        width,
        columns: vec![Column::default(); width * depth],
    };
    let tag = |tag| tag_entries("minecraft:block", tag).unwrap_or_default();
    let trees: HashSet<_> = ["minecraft:logs", "minecraft:leaves"]
        .into_iter()
        .flat_map(tag)
        .collect();
    let mut kinds: HashMap<u32, Kind> = HashMap::new();
    let mut kind = |state: BlockState| {
        *kinds.entry(state.0).or_insert_with(|| {
            let name = state.kind().and_then(Key::name).unwrap_or_default();
            let info = raw::data::block_state_info(state.0);
            if LIQUIDS.contains(&name.as_str()) {
                Kind::Liquid
            } else if info.is_ok_and(|info| info.flags & block_state_flag::OCCLUDING != 0)
                && !trees.contains(&name)
            {
                Kind::Ground
            } else {
                Kind::Nothing
            }
        })
    };
    // Sections come from below, so what is seen last is on top.
    let missing = area.read(call, world, |part, section| {
        let palette: Vec<_> = section.palette().iter().map(|state| kind(*state)).collect();
        let Some(blocks) = section.indices() else {
            return;
        };
        if palette.iter().all(|kind| *kind == Kind::Nothing) {
            return;
        }
        for ([x, y, z], place) in part.places() {
            let index = usize::from(blocks.get(place).copied().unwrap_or_default());
            let kind = palette.get(index).copied().unwrap_or(Kind::Nothing);
            if kind == Kind::Nothing {
                continue;
            }
            let [corner_x, corner_y, corner_z] = part.corner;
            let along = |corner: i32, inside: usize, from: i32| {
                let at = corner + i32::try_from(inside).unwrap_or_default() - from;
                usize::try_from(at).unwrap_or_default()
            };
            let (right, down) = (
                along(corner_x, x, area.from[0]),
                along(corner_z, z, area.from[2]),
            );
            let height = corner_y + i32::try_from(y).unwrap_or_default();
            if let Some(column) = ground.columns.get_mut(down * width + right) {
                if kind == Kind::Ground {
                    *column = Column {
                        ground: Some(height),
                        water: None,
                    };
                } else {
                    column.water = Some(height);
                }
            }
        }
    })?;
    Ok((ground, missing))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ground at the given heights; a negative one is one block of water.
    fn ground(width: usize, heights: &[i32]) -> Ground {
        let column = |height: &i32| Column {
            ground: Some(height.abs()),
            water: (*height < 0).then(|| height.abs() + 1),
        };
        Ground {
            width,
            columns: heights.iter().map(column).collect(),
        }
    }

    #[test]
    fn a_flat_place_is_dry() {
        // The left part is flat, but wet; on the right it rises by one.
        let rows = [70, 70, 70, 70, 70, 9, 64, 64, 64, 65];
        let rows: Vec<i32> = std::iter::repeat_n(rows, 4).flatten().collect();
        let mut land = ground(10, &rows);
        assert_eq!(land.flattest(4), [((0, 0), (70, 70)), ((6, 0), (64, 65))]);
        land.columns[0].water = Some(71);
        assert_eq!(land.flattest(4)[0].0, (1, 0));
        assert_eq!(land.flattest(5), []);
    }

    #[test]
    fn a_grid_has_a_height_for_each_step() {
        let land = ground(3, &[64, 65, 70, 66, 64, 70, -60, 61, 61]);
        assert_eq!(grid(&land, 2, 2, slope), ["2 0", "1 0"]);
        assert_eq!(grid(&land, 3, 3, slope), ["10"]);
    }
}
