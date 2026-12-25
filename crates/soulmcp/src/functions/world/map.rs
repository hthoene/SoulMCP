use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use soulkit::map_color::WATER;
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::worlds::environment;
use soulkit_server::sdk::chunk::{ChunkRead, ChunkSection, ChunkSections};
use soulkit_server::sdk::{BlockPos, BlockState, ErrorCode, Player, World, raw};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Picture, Stop};
use soulmcp_look::{Column, Map as Ground, Mark};

use super::super::places::{at as block, find, key};
use super::super::tick::{failed, look};
use super::super::{Own, Reply};

const LARGEST: u32 = 512;
/// The nether has a roof; below it there is something to see.
const BELOW_THE_ROOF: i32 = 100;

/// One picture at a time for the whole server.
static DRAWING: Mutex<()> = Mutex::new(());

record! {
    /// What to look at.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// The x of the middle; without x and z it is the spawn point.
        x: Option<i32>,
        /// The z of the middle.
        z: Option<i32>,
        /// Blocks from one side to the other, 16 to 512.
        size: u32 = 256,
        /// Only what is at this height or lower, to look below a roof.
        below: Option<i32>,
    }
}

record! {
    /// A player on the map.
    pub struct Seen {
        /// The number on the map.
        number: u32,
        /// Their name.
        name: String,
        /// Where they stand.
        position: BlockPos,
    }
}

record! {
    /// What the map shows.
    pub struct Answer {
        /// The world.
        world: String,
        /// The x of the left side.
        west: i32,
        /// The z of the upper side.
        north: i32,
        /// Blocks from one side to the other.
        size: u32,
        /// Pixels for each block.
        pixels_a_block: u32,
        /// Blocks between two lines; their coordinates stand above and on the left.
        blocks_between_lines: u32,
        /// The players on it.
        players: Vec<Seen>,
        /// Chunks nobody has been to yet: they are black, and looking does not make them.
        missing_chunks: u32,
    }
}

pub struct Map;

/// The colours of states, asked once for each.
#[derive(Default)]
struct Colors(HashMap<u32, u8>);

impl Colors {
    fn of(&mut self, state: BlockState) -> u8 {
        let known = self.0.entry(state.0).or_insert_with(|| {
            let info = raw::data::block_state_info(state.0);
            info.map_or(0, |info| u8::try_from(info.map_color).unwrap_or_default())
        });
        *known
    }
}

/// Looks down on the columns of a chunk, section by section from above.
fn see(
    chunk: &ChunkSections,
    below: i32,
    colors: &mut Colors,
    mut put: impl FnMut(usize, usize, Column),
) {
    let mut sections: Vec<&ChunkSection> = chunk.iter().collect();
    sections.sort_by_key(|section| std::cmp::Reverse(section.y()));
    let mut columns = [Column::default(); 256];
    // Columns of which the ground is still to be found.
    let mut open: Vec<usize> = (0..256).collect();
    for section in sections {
        let palette: Vec<u8> = section
            .palette()
            .iter()
            .map(|state| colors.of(*state))
            .collect();
        if palette.iter().all(|color| *color == 0) {
            // Water does not go on below air.
            open.retain(|place| columns.get(*place).is_some_and(|column| column.color == 0));
            continue;
        }
        let Some(blocks) = section.indices() else {
            continue;
        };
        open.retain(|&place| {
            let Some(column) = columns.get_mut(place) else {
                return false;
            };
            for y in (0..16_usize).rev() {
                let height = section.y() * 16 + i32::try_from(y).unwrap_or_default();
                if height > below {
                    continue;
                }
                let index = blocks.get(y * 256 + place).copied().unwrap_or_default();
                let color = palette.get(usize::from(index)).copied().unwrap_or_default();
                let is_water = u32::from(color) == WATER;
                if column.color != 0 {
                    // Below the surface of water.
                    if !is_water || column.depth == u8::MAX {
                        return false;
                    }
                    column.depth += 1;
                } else if color != 0 {
                    let height = i16::try_from(height).unwrap_or_default();
                    *column = Column {
                        color,
                        depth: u8::from(is_water),
                        height,
                    };
                    if !is_water {
                        return false;
                    }
                }
            }
            true
        });
        if open.is_empty() {
            break;
        }
    }
    for (place, column) in columns.into_iter().enumerate() {
        put(place % 16, place / 16, column);
    }
}

/// Reads the ground row of chunks by row, so that only one row is in memory at a time.
fn read(call: &Call<'_>, world: World, ground: &mut Ground, below: i32) -> Result<u32, Stop> {
    let mut sections = 0..=0;
    let info = world.info(|info| {
        let top = info.min_y + i32::try_from(info.height).unwrap_or_default() - 1;
        sections = (info.min_y >> 4)..=(top.min(below) >> 4);
    });
    info.map_err(failed)?;
    let ((west, north), size) = (ground.corner(), ground.size());
    let last = |from: i32| from.saturating_add(i32::try_from(size).unwrap_or(i32::MAX) - 1);
    let (mut missing, mut colors) = (0, Colors::default());
    let mut buffer = ChunkSections::new();
    for z in (north >> 4)..=(last(north) >> 4) {
        if !call.is_wanted() {
            return Err(Stop::refused("Nobody waits for the picture any more."));
        }
        let row: Vec<_> = ((west >> 4)..=(last(west) >> 4)).map(|x| (x, z)).collect();
        let copies = world.capture_chunks(&row).map_err(failed)?;
        for ((x, z), copy) in row.into_iter().zip(copies) {
            match copy.read(sections.clone(), ChunkRead::new(), &mut buffer) {
                Ok(()) => {}
                Err(error) if error.code() == ErrorCode::NotFound => {
                    missing += 1;
                    continue;
                }
                Err(error) => return Err(failed(error)),
            }
            see(&buffer, below, &mut colors, |right, down, column| {
                let block = |chunk: i32, inside: usize| {
                    chunk * 16 + i32::try_from(inside).unwrap_or_default()
                };
                ground.put((block(x, right), block(z, down)), column);
            });
        }
    }
    Ok(missing)
}

impl Own for Map {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "A picture of the ground from above, north at the top, with coordinates and \
            players. Look here before you choose a place, and again after you have built. Darker \
            water is deeper; brighter ground rises to the south.";
        Tool::read("world.map", text).title("Map").long()
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        if !(16..=LARGEST).contains(&input.size) {
            return Err(Stop::Refused(format!(
                "size has to be from 16 to {LARGEST}."
            )));
        }
        let middle = match (input.x, input.z) {
            (Some(x), Some(z)) => (x, z),
            (None, None) => {
                let spawn = look(call, world, |_, world| world.spawn_point())?;
                let spawn = block(spawn.pos);
                (spawn.x, spawn.z)
            }
            _ => return Err(Stop::refused("Give both x and z, or none of them.")),
        };
        let mut has_roof = false;
        let info = world.info(|info| has_roof = info.environment == environment::NETHER);
        info.map_err(failed)?;
        let below = input
            .below
            .unwrap_or(if has_roof { BELOW_THE_ROOF } else { i32::MAX });

        call.take_picture()?;
        let _alone = DRAWING.lock().unwrap_or_else(PoisonError::into_inner);
        let half = i32::try_from(input.size / 2).unwrap_or_default();
        // As far as worlds go.
        let edge = |at: i32| at.clamp(-30_000_000, 30_000_000) - half;
        let corner = (edge(middle.0), edge(middle.1));
        let mut ground = Ground::new(corner, input.size as usize);
        let missing_chunks = read(call, world, &mut ground, below)?;

        let (mut marks, mut players) = (Vec::new(), Vec::new());
        for at in Player::positions().unwrap_or_default() {
            let position = block(at.pos);
            let place = (position.x, position.z);
            if key(at.world) != key(world.0) || !ground.has(place) {
                continue;
            }
            let name = Player::new(at.player).name().unwrap_or_default();
            marks.push(Mark {
                at: place,
                number: marks.len() + 1,
            });
            players.push(Seen {
                number: u32::try_from(marks.len()).unwrap_or(u32::MAX),
                name,
                position,
            });
        }
        let bytes = ground.draw(&marks);
        let bytes = bytes.map_err(|error| Stop::Failed(format!("No picture: {error}.")))?;
        let number = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
        let answer = Answer {
            world: name,
            west: corner.0,
            north: corner.1,
            size: input.size,
            pixels_a_block: number(ground.scale()),
            blocks_between_lines: number(ground.grid()),
            players,
            missing_chunks,
        };
        let picture = Some(Picture {
            kind: "image/png",
            bytes,
        });
        Ok(Reply { answer, picture })
    }
}
