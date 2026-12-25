use std::collections::HashMap;
use std::sync::PoisonError;

use soulkit::map_color::{self, WATER};
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{BlockPos, BlockState, World, raw};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Picture, Question, Stop};
use soulmcp_look::{Eye, Look, Scene, Shape, Side};

use super::super::places::{find, heights, is_inside, is_same, plain};
use super::super::{Own, Reply};
use super::DRAWING;
use super::area::Area;

const LARGEST: u32 = 128;
/// How far somebody sees along x and z, and up and down.
const SIGHT: i32 = 64;
/// How far in front of the eye the middle of that is.
const AHEAD: f64 = 48.0;
/// How far what is looked at may be from the eye.
const FURTHEST: f64 = 100.0;
/// Plants that grow by themselves everywhere and hide the ground.
const WILD: [&str; 9] = [
    "bush",
    "fern",
    "large_fern",
    "seagrass",
    "short_dry_grass",
    "short_grass",
    "tall_dry_grass",
    "tall_grass",
    "tall_seagrass",
];
/// Boxes of one block that are drawn.
const MOST_BOXES: usize = 16;
/// Blocks that maps leave out, such as torches, and glass.
const NAMELESS: [u8; 3] = [170, 155, 130];
const GLASS: [u8; 3] = [200, 225, 235];
const SIDES: [(&str, i8, i8); 8] = [
    ("north", 0, -1),
    ("northeast", 1, -1),
    ("east", 1, 0),
    ("southeast", 1, 1),
    ("south", 0, 1),
    ("southwest", -1, 1),
    ("west", -1, 0),
    ("northwest", -1, -1),
];

record! {
    /// What to look at, and from where.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// What to look at, such as the door of a house. It is in the middle.
        at: BlockPos,
        /// From which of the eight sides at an angle, such as `north` or `southeast`.
        side: String = "southeast".to_owned(),
        /// At an angle: how many blocks wide the picture is, 8 to 128.
        size: u32 = 48,
        /// Instead of an angle: the block the eyes are in.
        eye: Option<BlockPos>,
        /// Only what is at this height or lower, to look into a house without its roof.
        below: Option<i32>,
    }
}

record! {
    /// What the picture shows.
    pub struct Answer {
        /// The world.
        world: String,
        /// The lowest northwestern corner of what is on it.
        from: BlockPos,
        /// The highest southeastern corner.
        to: BlockPos,
        /// Where one looks to, such as `northwest and down`.
        looking: String,
        /// Chunks nobody has been to yet: there is nothing on the picture, and looking does not
        /// make them.
        missing_chunks: u32,
    }
}

pub struct View;

/// A block with the middle of it.
fn middle(at: BlockPos) -> [f64; 3] {
    [at.x, at.y, at.z].map(|at| f64::from(at) + 0.5)
}

/// Towards which side somebody looks.
fn direction(from: [f64; 3], to: [f64; 3]) -> String {
    let [x, y, z] = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let flat = x.hypot(z);
    let part = |along: f64| match along / flat.max(1e-6) {
        part if part > 0.38 => 1,
        part if part < -0.38 => -1,
        _ => 0,
    };
    let to = (part(x), part(z));
    let side = SIDES.iter().find(|(_, x, z)| (*x, *z) == to);
    let side = side.filter(|_| flat > 0.0).map(|(name, ..)| *name);
    let slope = match y / flat.max(1e-6) {
        slope if slope > 0.25 => Some("up"),
        slope if slope < -0.25 => Some("down"),
        _ => None,
    };
    let parts: Vec<_> = side.into_iter().chain(slope).collect();
    parts.join(" and ")
}

/// How a state looks; nothing for air and what nobody sees.
fn look(state: BlockState) -> Option<Look> {
    let kind = plain(state.text().ok()?.split('[').next()?);
    if WILD.contains(&kind.as_str()) {
        return None;
    }
    let info = raw::data::block_state_info(state.0).ok()?;
    let mut boxes = Vec::new();
    let zero = BlockPos { x: 0, y: 0, z: 0 };
    let outline = raw::blocks::state_outline(state.0, zero, &mut |one| {
        #[allow(clippy::cast_possible_truncation, reason = "from 0 to 1")]
        let corner = |x: f64, y: f64, z: f64| [x as f32, y as f32, z as f32];
        boxes.push([
            corner(one.min.x, one.min.y, one.min.z),
            corner(one.max.x, one.max.y, one.max.z),
        ]);
    });
    outline.ok()?;
    let is_full = matches!(boxes[..], [[[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]]]);
    let is_water = info.map_color == WATER && boxes.len() <= 1;
    if boxes.is_empty() && info.map_color == 0 {
        return None;
    }
    // Water and lava have no outline.
    let shape = if is_full || boxes.is_empty() {
        Shape::Full
    } else {
        boxes.truncate(MOST_BOXES);
        Shape::Boxes(boxes)
    };
    let nameless = if is_full { GLASS } else { NAMELESS };
    Some(Look {
        color: map_color::of(info.map_color).unwrap_or(nameless),
        shape,
        is_clear: is_water || (info.map_color == 0 && is_full),
    })
}

/// Reads an area. Each block takes two bytes.
fn read(call: &Call<'_>, world: World, area: Area) -> Result<(Scene, u32), Stop> {
    let size = area.size().map(|size| usize::try_from(size).unwrap_or(1));
    let mut scene = Scene::new(area.from, size, Vec::new());
    let mut known: HashMap<u32, u16> = HashMap::new();
    let mut numbers = Vec::new();
    let missing = area.read(call, world, |part, section| {
        numbers.clear();
        numbers.extend(section.palette().iter().map(|state| {
            let new = || look(*state).map_or(0, |look| scene.look(look));
            *known.entry(state.0).or_insert_with(new)
        }));
        let Some(blocks) = section.indices() else {
            return;
        };
        if numbers.iter().all(|number| *number == 0) {
            return;
        }
        for (inside, place) in part.places() {
            let index = usize::from(blocks.get(place).copied().unwrap_or_default());
            let number = numbers.get(index).copied().unwrap_or_default();
            if number != 0 {
                let mut at = part.corner;
                for (at, inside) in at.iter_mut().zip(inside) {
                    *at += i32::try_from(inside).unwrap_or_default();
                }
                scene.put(at, number);
            }
        }
    })?;
    Ok((scene, missing))
}

fn side(name: &str) -> Result<Side, Stop> {
    let name = name.trim().to_lowercase().replace(['-', ' ', '_'], "");
    let found = SIDES.iter().find(|(own, ..)| *own == name);
    let found = found.map(|(_, x, z)| Side { x: *x, z: *z });
    found.ok_or_else(|| {
        let names: Vec<_> = SIDES.iter().map(|(own, ..)| *own).collect();
        Stop::Refused(format!("side is one of {}.", names.join(", ")))
    })
}

impl Own for View {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "A picture of a house or whatever else you have made, at an angle or through the eyes \
            of a player in front of it. In the colours of maps, without textures, wild grass, animals and \
            players.";
        Tool::read("world.view", text)
            .title("Picture at an angle")
            .long()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (world, _) = find(call, input.world.as_deref())?;
        is_inside(world, input.at)?;
        side(&input.side)?;
        if !(8..=LARGEST).contains(&input.size) {
            return Err(Stop::Refused(format!(
                "size has to be from 8 to {LARGEST}."
            )));
        }
        if let Some(eye) = input.eye {
            is_inside(world, eye)?;
            if is_same(eye, input.at) {
                return Err(Stop::refused("eye and at are the same block."));
            }
            let ([x, y, z], to) = (middle(eye), middle(input.at));
            if (to[0] - x).hypot(to[1] - y).hypot(to[2] - z) > FURTHEST {
                let why = format!("eye is too far from at: up to {FURTHEST} blocks.");
                return Err(Stop::Refused(why));
            }
        }
        Ok(None)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let (low, high) = heights(world)?;
        let high = high.min(input.below.unwrap_or(i32::MAX));
        if high < low {
            return Err(Stop::Refused(format!("The world begins at y {low}.")));
        }
        let to = middle(input.at);
        let level = |y: i32| y.clamp(low, high);
        let (area, eye, looking) = if let Some(eye) = input.eye {
            let from = middle(eye);
            let (x, z) = (to[0] - from[0], to[2] - from[2]);
            let ahead = AHEAD / x.hypot(z).max(AHEAD / 8.0).max(1.0);
            let along = |from: f64, way: f64| super::super::places::block(from + way * ahead);
            let (x, z) = (along(from[0], x), along(from[2], z));
            let corner = |by: i32| BlockPos {
                x: x + by,
                y: level(eye.y.midpoint(input.at.y) + by),
                z: z + by,
            };
            let area = Area::new(corner(-SIGHT), corner(SIGHT - 1));
            (area, Eye::Point { from, to }, direction(from, to))
        } else {
            let side = side(&input.side)?;
            let size = i32::try_from(input.size).unwrap_or_default();
            let at = input.at;
            let corner = |by: i32, y: i32| BlockPos {
                x: at.x + by,
                y: level(y),
                z: at.z + by,
            };
            // More of what stands there than of the ground below.
            let from = corner(-size / 2, at.y - size / 4);
            let area = Area::new(from, corner(size - size / 2 - 1, at.y + size));
            let away = [-f64::from(side.x), -1.0, -f64::from(side.z)];
            (area, Eye::Side(side), direction([0.0; 3], away))
        };

        call.take_picture()?;
        let _alone = DRAWING.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut scene, missing_chunks) = read(call, world, area)?;
        if let Eye::Point { from, .. } = eye {
            if scene.is_inside_a_block(from) {
                let why = "The eye is inside of a block and sees nothing. Take a free place.";
                return Err(Stop::refused(why));
            }
        } else {
            scene.trim();
        }
        let bytes = scene.draw(eye, || call.is_wanted());
        let bytes = bytes.map_err(|error| Stop::Failed(format!("No picture: {error}.")))?;
        let Some(bytes) = bytes else {
            call.go_on()?;
            return Err(Stop::refused("It was stopped."));
        };
        let [from, mut to] = [area.from, area.to];
        let height = i32::try_from(scene.size()[1]).unwrap_or_default();
        to[1] = from[1] + height - 1;
        let place = |[x, y, z]: [i32; 3]| BlockPos { x, y, z };
        let answer = Answer {
            world: name,
            from: place(from),
            to: place(to),
            looking,
            missing_chunks,
        };
        let picture = Some(Picture {
            kind: "image/png",
            bytes,
        });
        Ok(Reply { answer, picture })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_where_one_looks_to() {
        let to = |x, y, z| direction([0.0; 3], [x, y, z]);
        assert_eq!(to(0.0, 0.0, -9.0), "north");
        assert_eq!(to(5.0, -6.0, 5.0), "southeast and down");
        assert_eq!(to(0.0, 3.0, 0.0), "up");
        assert_eq!(to(-10.0, 1.0, 1.0), "west");
    }

    #[test]
    fn sides_are_found_however_they_are_written() {
        assert_eq!(side("North-East").unwrap(), Side { x: 1, z: -1 });
        side("above").unwrap_err();
    }
}
