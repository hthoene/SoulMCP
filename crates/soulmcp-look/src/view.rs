//! Blocks at an angle, or as somebody sees them who stands there: a ray for each pixel through a
//! copy of the area.

use std::io;

use crate::digits;
use crate::paper::{INK, LETTER, Paper, encode};

/// Pixels of the picture.
pub const WIDTH: usize = 1024;
/// Pixels from top to bottom.
pub const HEIGHT: usize = 768;
/// Pixels around the blocks for the coordinates.
const MARGIN: f32 = 62.0;
/// How steep one looks down at an angle: down for each block forward.
const STEEP: f32 = 0.7;
/// Half of what somebody sees from top to bottom, for each block forward.
const OPENING: f32 = 0.62;
const BEHIND: [f32; 3] = [226.0, 232.0, 240.0];
const SKY: [f32; 3] = [150.0, 185.0, 235.0];
/// What one still sees through a clear block.
const CLEAR: f32 = 0.55;
/// How much light is left where the area was cut through the ground.
const CUT: f32 = 0.35;
/// The part of a block that is its edge.
const EDGE: f32 = 0.05;

type Point = [f32; 3];

/// The form of a block.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// The whole block.
    Full,
    /// Boxes in it, each from its lowest to its highest corner, from 0 to 1.
    Boxes(Vec<[Point; 2]>),
}

/// How a kind of block looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// Its colour.
    pub color: [u8; 3],
    /// Its form.
    pub shape: Shape,
    /// Whether one sees through it, as through glass and water.
    pub is_clear: bool,
}

/// From where one looks at an angle: 1 is east or south, -1 west or north.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    /// West or east.
    pub x: i8,
    /// North or south.
    pub z: i8,
}

/// Where one looks from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Eye {
    /// At the whole area at an angle, from this side.
    Side(Side),
    /// From one place towards another one, in the coordinates of the world.
    Point {
        /// The eye.
        from: [f64; 3],
        /// What is in the middle of the picture.
        to: [f64; 3],
    },
}

/// A box of blocks.
#[derive(Clone, Debug)]
pub struct Scene {
    corner: [i32; 3],
    size: [usize; 3],
    /// Which look each has, one more than its place; 0 is nothing. Layers from below, then rows
    /// from the north.
    blocks: Vec<u16>,
    looks: Vec<Look>,
    /// Whether there is only air above it, so that its top is no cut.
    has_sky: bool,
}

/// What a ray has hit.
struct Hit {
    /// How far away.
    far: f32,
    /// The axis its side looks along.
    axis: usize,
    /// Whether that is the side the ray comes from above.
    is_top: bool,
}

/// A picture that is being computed.
struct Camera {
    /// The middle of the eye, in blocks from the corner.
    from: Point,
    forward: Point,
    right: Point,
    up: Point,
    /// Pixels for a block at an angle; `None` for somebody who stands there.
    scale: Option<f32>,
}

fn dot(a: Point, b: Point) -> f32 {
    let [x, y, z] = a;
    x * b[0] + y * b[1] + z * b[2]
}

fn along(from: Point, way: Point, far: f32) -> Point {
    let mut to = from;
    for (to, way) in to.iter_mut().zip(way) {
        *to += way * far;
    }
    to
}

fn unit(way: Point) -> Point {
    let length = dot(way, way).sqrt().max(1e-6);
    way.map(|part| part / length)
}

#[allow(clippy::cast_precision_loss, reason = "small numbers")]
fn real(number: usize) -> f32 {
    number as f32
}

/// The number of a cell; -1 is outside.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a box has at most some hundred blocks"
)]
fn cell(at: f32) -> i32 {
    at.floor() as i32
}

/// A pixel; far outside of the picture is still outside.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it stops at the ends of the numbers"
)]
fn pixel(at: f32) -> usize {
    if at < 0.0 {
        usize::MAX / 4
    } else {
        at as usize
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a colour ends at 255"
)]
fn byte(part: f32) -> u8 {
    part.clamp(0.0, 255.0) as u8
}

/// Where a ray enters and leaves a box, and through a side of which axis it enters.
fn through(from: Point, way: Point, [low, high]: [Point; 2]) -> Option<(f32, f32, usize)> {
    let (mut enters, mut leaves, mut axis) = (f32::NEG_INFINITY, f32::INFINITY, 0);
    let axes = from.iter().zip(way).zip(low).zip(high).enumerate();
    for (this, (((from, way), low), high)) in axes {
        if way.abs() < 1e-9 {
            if *from < low || *from > high {
                return None;
            }
            continue;
        }
        let (one, other) = ((low - from) / way, (high - from) / way);
        let (near, far) = if one < other {
            (one, other)
        } else {
            (other, one)
        };
        if near > enters {
            (enters, axis) = (near, this);
        }
        leaves = leaves.min(far);
    }
    (enters <= leaves && leaves >= 0.0).then_some((enters, leaves, axis))
}

impl Scene {
    /// An empty one; `corner` is its lowest northwestern block, `size` its blocks along x, y and z.
    pub fn new(corner: [i32; 3], size: [usize; 3], looks: Vec<Look>) -> Self {
        Self {
            corner,
            size,
            blocks: vec![0; size.iter().product()],
            looks,
            has_sky: false,
        }
    }

    /// Adds a look, and answers its number for [`put`](Self::put).
    pub fn look(&mut self, look: Look) -> u16 {
        if self.looks.len() >= usize::from(u16::MAX) {
            return 0;
        }
        self.looks.push(look);
        u16::try_from(self.looks.len()).unwrap_or_default()
    }

    fn place(&self, [x, y, z]: [i32; 3]) -> Option<usize> {
        let [x, y, z] = [x, y, z].map(|at| usize::try_from(at).ok());
        let (x, y, z) = (x?, y?, z?);
        let [width, height, depth] = self.size;
        (x < width && y < height && z < depth).then_some((y * depth + z) * width + x)
    }

    /// Gives a block of the world its look by its number, 0 for none. Outside it is left out.
    pub fn put(&mut self, at: [i32; 3], look: u16) {
        let mut inside = at;
        for (inside, corner) in inside.iter_mut().zip(self.corner) {
            *inside = inside.saturating_sub(corner);
        }
        if let Some(place) = self.place(inside)
            && let Some(block) = self.blocks.get_mut(place)
        {
            *block = look;
        }
    }

    /// Leaves out the empty layers above everything.
    pub fn trim(&mut self) {
        let layer = self.size[0] * self.size[2];
        let last = self.blocks.iter().rposition(|look| *look != 0);
        let height = last.map_or(1, |last| last / layer.max(1) + 1);
        self.blocks.truncate(height * layer);
        self.has_sky = height < self.size[1];
        self.size[1] = height;
    }

    /// Blocks along x, y and z.
    pub const fn size(&self) -> [usize; 3] {
        self.size
    }

    /// Whether somebody at this place of the world has their eyes in a block.
    pub fn is_inside_a_block(&self, at: [f64; 3]) -> bool {
        let from = self.local(at);
        let look = self.look_at(from.map(cell));
        look.is_some_and(|look| !look.is_clear && look.shape == Shape::Full)
    }

    #[allow(clippy::cast_possible_truncation, reason = "close to the corner")]
    fn local(&self, at: [f64; 3]) -> Point {
        let mut local = [0.0; 3];
        for ((local, at), corner) in local.iter_mut().zip(at).zip(self.corner) {
            *local = (at - f64::from(corner)) as f32;
        }
        local
    }

    fn look_at(&self, cell: [i32; 3]) -> Option<&Look> {
        let number = self.blocks.get(self.place(cell)?)?;
        self.looks.get(usize::from(*number).checked_sub(1)?)
    }

    fn camera(&self, eye: Eye) -> Camera {
        let (forward, from) = match eye {
            Eye::Side(side) => {
                let away = [-f32::from(side.x), 0.0, -f32::from(side.z)];
                let [x, _, z] = unit(away);
                (unit([x, -STEEP, z]), [0.0; 3])
            }
            Eye::Point { from, to } => {
                let (from, to) = (self.local(from), self.local(to));
                (
                    unit([to[0] - from[0], to[1] - from[1], to[2] - from[2]]),
                    from,
                )
            }
        };
        // Straight up or down north is up.
        let flat = if forward[0].hypot(forward[2]) < 1e-3 {
            [0.0, 0.0, -1.0]
        } else {
            forward
        };
        let right = unit([-flat[2], 0.0, flat[0]]);
        let up = [
            right[1] * forward[2] - right[2] * forward[1],
            right[2] * forward[0] - right[0] * forward[2],
            right[0] * forward[1] - right[1] * forward[0],
        ];
        let mut camera = Camera {
            from,
            forward,
            right,
            up,
            scale: None,
        };
        if matches!(eye, Eye::Side(_)) {
            camera.fit(self.size.map(real));
        }
        camera
    }

    /// The first thing a ray meets in one block.
    fn hit(look: &Look, from: Point, way: Point, entry: (f32, usize)) -> Option<Hit> {
        let is_top = |axis: usize| axis == 1 && way[1] < 0.0;
        let Shape::Boxes(boxes) = &look.shape else {
            let (far, axis) = entry;
            return Some(Hit {
                far,
                axis,
                is_top: is_top(axis),
            });
        };
        let hits = boxes.iter().filter_map(|one| through(from, way, *one));
        let first = hits.min_by(|one, other| one.0.total_cmp(&other.0));
        first.map(|(far, _, axis)| Hit {
            far,
            axis,
            is_top: is_top(axis),
        })
    }

    /// What one sees along a ray.
    fn color(&self, camera: &Camera, from: Point, way: Point) -> [u8; 3] {
        let behind = match camera.scale {
            Some(_) => BEHIND,
            // Lighter at the horizon.
            None => {
                SKY.map(|part| part + (245.0 - part) * (1.0 - way[1].abs() * 2.0).max(0.0) * 0.6)
            }
        };
        let size = self.size.map(real);
        let Some((enters, leaves, axis)) = through(from, way, [[0.0; 3], size]) else {
            return behind.map(byte);
        };
        let start = enters.max(0.0);
        let at = along(from, way, start + 1e-4);
        let mut here = at.map(cell);
        for (here, size) in here.iter_mut().zip(self.size) {
            // The entry lies on the border.
            let last = i32::try_from(size).unwrap_or(i32::MAX) - 1;
            *here = (*here).clamp(0, last);
        }
        let mut entry = (start, axis);
        let is_sky = axis == 1 && self.has_sky;
        let mut is_cut = enters > 0.0 && camera.scale.is_some() && !is_sky;
        let (mut seen, mut left) = ([0.0_f32; 3], 1.0_f32);
        let mut last_clear: Option<&Look> = None;
        let add = |seen: &mut Point, color: Point, much: f32| {
            for (seen, color) in seen.iter_mut().zip(color) {
                *seen += color * much;
            }
        };
        while entry.0 <= leaves {
            let look = self.look_at(here);
            if let Some(look) = look {
                let corner = here.map(f64::from);
                #[allow(clippy::cast_possible_truncation, reason = "some hundred at most")]
                let corner = corner.map(|at| at as f32);
                let local = [
                    from[0] - corner[0],
                    from[1] - corner[1],
                    from[2] - corner[2],
                ];
                if let Some(hit) = Self::hit(look, local, way, entry) {
                    let color = look.color.map(f32::from);
                    if look.is_clear {
                        // Only the surface, not every block of a lake.
                        let passes = if last_clear == Some(look) {
                            0.92
                        } else {
                            CLEAR
                        };
                        add(&mut seen, color, left * (1.0 - passes));
                        left *= passes;
                    } else {
                        let place = along(local, way, hit.far);
                        let light = camera.light(&hit, place, is_cut);
                        add(&mut seen, color.map(|part| part * light), left);
                        return seen.map(byte);
                    }
                }
            }
            last_clear = look.filter(|look| look.is_clear);
            if left < 0.04 {
                break;
            }
            is_cut = false;
            // Into the next block.
            let mut next = (f32::INFINITY, 0);
            for axis in 0..3 {
                let (way, at, from) = (way[axis], here[axis], from[axis]);
                if way.abs() < 1e-9 {
                    continue;
                }
                let border = if way > 0.0 { at + 1 } else { at };
                #[allow(clippy::cast_precision_loss, reason = "some hundred at most")]
                let far = (border as f32 - from) / way;
                if far < next.0 {
                    next = (far, axis);
                }
            }
            let axis = next.1;
            here[axis] += if way[axis] > 0.0 { 1 } else { -1 };
            if self.place(here).is_none() {
                break;
            }
            entry = next;
        }
        add(&mut seen, behind, left);
        seen.map(byte)
    }

    /// Draws it as a PNG. `None` if `goes_on`, which is asked again and again, says no.
    pub fn draw(&self, eye: Eye, mut goes_on: impl FnMut() -> bool) -> io::Result<Option<Vec<u8>>> {
        let camera = self.camera(eye);
        let mut paper = Paper {
            width: WIDTH,
            pixels: vec![0; WIDTH * HEIGHT * 3],
        };
        for y in 0..HEIGHT {
            if y % 16 == 0 && !goes_on() {
                return Ok(None);
            }
            for x in 0..WIDTH {
                let (from, way) = camera.ray(real(x) + 0.5, real(y) + 0.5);
                paper.put(x, y, self.color(&camera, from, way));
            }
        }
        if let Eye::Side(side) = eye {
            self.numbers(&mut paper, &camera, side);
        }
        encode(&paper, WIDTH, HEIGHT).map(Some)
    }

    /// Writes coordinates beside the edges in front and on the left.
    fn numbers(&self, paper: &mut Paper, camera: &Camera, side: Side) {
        let size = self.size.map(real);
        let middle = camera.pixel([size[0] / 2.0, 0.0, size[2] / 2.0]).0;
        let front = |side: i8, size: f32| if side > 0 { size } else { 0.0 };
        let (front_x, front_z) = (front(side.x, size[0]), front(side.z, size[2]));
        // The corner that stands furthest left.
        let corners = [
            [0.0, 0.0],
            [size[0], 0.0],
            [0.0, size[2]],
            size_of_ground(size),
        ];
        let at = |[x, z]: [f32; 2]| camera.pixel([x, 0.0, z]).0;
        let left = corners.into_iter().min_by(|a, b| at(*a).total_cmp(&at(*b)));
        let left = left.unwrap_or_default();
        for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
            // Along an edge that one sees only as a point there is nothing to count.
            if (axis == 0 && side.z == 0) || (axis == 2 && side.x == 0) {
                continue;
            }
            let count = self.size[axis];
            let mut step = 1;
            while count / step > 6 {
                step *= 2;
            }
            let step = i32::try_from(step).unwrap_or(i32::MAX);
            let blocks = (self.corner[axis]..).take(count).enumerate();
            for (place, block) in blocks.filter(|(_, block)| block.rem_euclid(step) == 0) {
                let mut at = [front_x, 0.0, front_z];
                if axis == 1 {
                    at = [left[0], 0.0, left[1]];
                }
                at[axis] = real(place) + if axis == 1 { 0.0 } else { 0.5 };
                let (x, y) = camera.pixel(at);
                let text = format!("{name}{block}");
                let wide = real(text.len() * digits::STEP * LETTER);
                let (dot, corner) = if axis == 1 {
                    ((x - 6.0, y), (x - wide - 8.0, y - real(digits::HEIGHT)))
                } else if x < middle {
                    ((x, y + 5.0), (x - wide, y + 9.0))
                } else {
                    ((x, y + 5.0), (x, y + 9.0))
                };
                for part in 0..9 {
                    let part = (real(part % 3), real(part / 3));
                    paper.put(
                        pixel(dot.0 + part.0 - 1.0),
                        pixel(dot.1 + part.1 - 1.0),
                        INK,
                    );
                }
                paper.write((pixel(corner.0), pixel(corner.1)), &text, INK);
            }
        }
    }
}

const fn size_of_ground([x, _, z]: Point) -> [f32; 2] {
    [x, z]
}

impl Camera {
    /// Takes the whole box into the picture.
    fn fit(&mut self, size: Point) {
        let (mut low, mut high) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for corner in 0..8_u8 {
            let mut at = [0.0; 3];
            for (axis, (at, size)) in at.iter_mut().zip(size).enumerate() {
                *at = if corner >> axis & 1 == 1 { size } else { 0.0 };
            }
            let seen = [dot(at, self.right), dot(at, self.up)];
            for ((low, high), seen) in low.iter_mut().zip(&mut high).zip(seen) {
                (*low, *high) = (low.min(seen), high.max(seen));
            }
        }
        let room = [real(WIDTH) - 2.0 * MARGIN, real(HEIGHT) - 2.0 * MARGIN];
        let scale = (room[0] / (high[0] - low[0])).min(room[1] / (high[1] - low[1]));
        let middle = [low[0].midpoint(high[0]), low[1].midpoint(high[1])];
        let to = along(along([0.0; 3], self.right, middle[0]), self.up, middle[1]);
        // Far enough back to be in front of everything.
        let back = size.iter().sum::<f32>() * 2.0;
        self.from = along(to, self.forward, -back);
        self.scale = Some(scale);
    }

    /// Where a ray through a pixel begins and goes.
    fn ray(&self, x: f32, y: f32) -> (Point, Point) {
        let (x, y) = (x - real(WIDTH) / 2.0, real(HEIGHT) / 2.0 - y);
        if let Some(scale) = self.scale {
            let from = along(along(self.from, self.right, x / scale), self.up, y / scale);
            return (from, self.forward);
        }
        let wide = OPENING / (real(HEIGHT) / 2.0);
        let way = along(along(self.forward, self.right, x * wide), self.up, y * wide);
        (self.from, unit(way))
    }

    /// Where a place is on the picture, at an angle.
    fn pixel(&self, at: Point) -> (f32, f32) {
        let way = along(at, self.from, -1.0);
        let scale = self.scale.unwrap_or(1.0);
        (
            real(WIDTH) / 2.0 + dot(way, self.right) * scale,
            real(HEIGHT) / 2.0 - dot(way, self.up) * scale,
        )
    }

    /// How light a side is at a place of its block.
    fn light(&self, hit: &Hit, place: Point, is_cut: bool) -> f32 {
        if is_cut {
            return CUT;
        }
        let light = match hit.axis {
            0 => 0.64,
            1 if hit.is_top => 1.0,
            1 => 0.5,
            _ => 0.82,
        };
        // Edges only where they are not just noise.
        let is_near = self.scale.map_or(hit.far < 28.0, |scale| scale > 7.0);
        let is_edge =
            |(axis, at): (usize, &f32)| axis != hit.axis && !(EDGE..=1.0 - EDGE).contains(at);
        if is_near && place.iter().enumerate().any(is_edge) {
            light * 0.86
        } else {
            light
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a test stops where something is wrong")]
mod tests {
    use super::*;

    const RED: [u8; 3] = [200, 0, 0];
    const GREEN: [u8; 3] = [0, 200, 0];
    const BLUE: [u8; 3] = [0, 0, 200];

    fn solid(color: [u8; 3]) -> Look {
        Look {
            color,
            shape: Shape::Full,
            is_clear: false,
        }
    }

    fn drawn(scene: &Scene, eye: Eye) -> Vec<u8> {
        let file = scene.draw(eye, || true).unwrap().unwrap();
        let mut reader = png::Decoder::new(io::Cursor::new(file))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        pixels
    }

    /// The color of one pixel, which costs less than the whole picture.
    fn at(scene: &Scene, eye: Eye, (x, y): (f32, f32)) -> [u8; 3] {
        let camera = scene.camera(eye);
        let (from, way) = camera.ray(x.floor() + 0.5, y.floor() + 0.5);
        scene.color(&camera, from, way)
    }

    /// A green floor with a red pillar on it, in a corner of the world far away.
    fn garden() -> Scene {
        let mut scene = Scene::new([-1000, 60, 2000], [16, 12, 16], Vec::new());
        let (green, red) = (scene.look(solid(GREEN)), scene.look(solid(RED)));
        for x in 0..16 {
            for z in 0..16 {
                scene.put([-1000 + x, 60, 2000 + z], green);
            }
        }
        for y in 61..66 {
            scene.put([-992, y, 2008], red);
        }
        scene
    }

    #[test]
    fn each_side_shows_what_stands_there() {
        let mut scene = garden();
        scene.trim();
        assert_eq!(scene.size(), [16, 6, 16]);
        for (x, z) in [
            (1, 1),
            (1, 0),
            (1, -1),
            (0, -1),
            (-1, -1),
            (-1, 0),
            (-1, 1),
            (0, 1),
        ] {
            let side = Side { x, z };
            let eye = Eye::Side(side);
            let camera = scene.camera(eye);
            // The top of the pillar, and the floor beside it.
            assert_eq!(
                at(&scene, eye, camera.pixel([8.5, 6.0, 8.5])),
                RED,
                "{side:?}"
            );
            assert_eq!(
                at(&scene, eye, camera.pixel([2.5, 1.0, 13.5])),
                GREEN,
                "{side:?}"
            );
            // A side of the pillar has less light.
            let (x, z) = (8.5 + f32::from(x) / 2.0, 8.5 + f32::from(z) / 2.0);
            let [red, green, _] = at(&scene, eye, camera.pixel([x, 3.5, z]));
            assert!((100..180).contains(&red) && green == 0, "{side:?}: {red}");
        }
    }

    #[test]
    fn somebody_sees_what_is_in_front_of_them() {
        let mut scene = garden();
        let blue = scene.look(Look {
            is_clear: true,
            ..solid(BLUE)
        });
        let from = [-991.5, 63.5, 2002.5];
        let eye = |to| Eye::Point { from, to };
        assert!(!scene.is_inside_a_block(from));
        assert!(scene.is_inside_a_block([-991.5, 63.5, 2008.5]));
        let middle = (real(WIDTH) / 2.0, real(HEIGHT) / 2.0);
        let ahead = [-991.5, 63.5, 2008.5];
        let [red, green, _] = at(&scene, eye(ahead), middle);
        assert!(red > 150 && green == 0);
        let edge = (real(WIDTH) - 2.0, middle.1);
        let [red, _, _] = at(&scene, eye([-980.0, 63.5, 2002.5]), edge);
        assert!(
            red > 100,
            "the pillar is south, so on the right of somebody who looks east"
        );
        // Through glass, and with the eyes on straight up.
        scene.put([-992, 63, 2005], blue);
        let [red, _, blue] = at(&scene, eye(ahead), middle);
        assert!(red > 80 && blue > 60, "{red} {blue}");
        drawn(&scene, eye([-991.5, 80.0, 2002.5]));
    }

    #[test]
    fn a_slab_is_half_as_high() {
        let mut scene = Scene::new([0, 0, 0], [3, 3, 3], Vec::new());
        let slab = Shape::Boxes(vec![[[0.0; 3], [1.0, 0.5, 1.0]]]);
        let slab = scene.look(Look {
            shape: slab,
            ..solid(RED)
        });
        scene.put([1, 1, 1], slab);
        let look = |height| {
            let to = [1.5, height, 1.5];
            let eye = Eye::Point {
                from: [1.5, height, 0.2],
                to,
            };
            at(&scene, eye, (real(WIDTH) / 2.0, real(HEIGHT) / 2.0))[1]
        };
        assert_eq!(look(1.25), 0);
        assert!(look(1.75) > 100, "the sky above it");
    }

    #[test]
    fn whoever_does_not_wait_any_more_gets_nothing() {
        assert!(
            garden()
                .draw(Eye::Side(Side { x: 1, z: 1 }), || false)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn edges_of_the_numbers_are_no_trouble() {
        let mut scene = Scene::new([i32::MAX - 3, i32::MIN, 0], [1, 1, 1], Vec::new());
        let red = scene.look(solid(RED));
        scene.put([i32::MAX - 3, i32::MIN, 0], red);
        scene.trim();
        drawn(&scene, Eye::Side(Side { x: 0, z: 1 }));
        let empty = Scene::new([0; 3], [4, 4, 4], Vec::new());
        drawn(
            &empty,
            Eye::Point {
                from: [-50.0, 2.0, 2.0],
                to: [2.0, 2.0, 2.0],
            },
        );
    }
}
