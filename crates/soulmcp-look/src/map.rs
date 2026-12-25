//! The ground from above, as maps of the game show it: north is up.

use std::io;

use soulkit::map_color::{self, WATER};

use crate::digits;

/// Pixels for the numbers beside and above the picture.
const LEFT: usize = 76;
const TOP: usize = 26;
/// Pixels of the picture itself at most.
const MOST: usize = 1024;
/// How large the numbers are drawn.
const LETTER: usize = 2;
/// Where there is nothing: not generated, or nothing below the height that was asked for.
const NOTHING: [u8; 3] = [24, 24, 28];
const PAPER: [u8; 3] = [245, 245, 240];
const INK: [u8; 3] = [20, 20, 20];
const MARK: [u8; 3] = [230, 20, 60];

/// What one sees of a column of blocks from above.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Column {
    /// The number of the colour on maps; 0 for nothing.
    pub color: u8,
    /// How many blocks of water one looks through.
    pub depth: u8,
    /// The height of what one sees.
    pub height: i16,
}

/// Something to point at, such as a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Its block.
    pub at: (i32, i32),
    /// The number beside it.
    pub number: usize,
}

/// A square of ground.
#[derive(Clone, Debug)]
pub struct Map {
    corner: (i32, i32),
    size: usize,
    columns: Vec<Column>,
}

struct Paper {
    width: usize,
    pixels: Vec<u8>,
}

impl Paper {
    fn put(&mut self, x: usize, y: usize, [r, g, b]: [u8; 3]) {
        if x >= self.width {
            return;
        }
        let at = (y * self.width + x) * 3;
        if let Some(pixel) = self.pixels.get_mut(at..at + 3) {
            pixel.copy_from_slice(&[r, g, b]);
        }
    }

    fn darken(&mut self, x: usize, y: usize) {
        let at = (y * self.width + x) * 3;
        for part in self.pixels.get_mut(at..at + 3).into_iter().flatten() {
            *part /= 2;
        }
    }

    fn write(&mut self, (left, top): (usize, usize), text: &str, color: [u8; 3]) {
        for (x, y) in digits::pixels(text) {
            for part in 0..LETTER * LETTER {
                let (right, down) = (part % LETTER, part / LETTER);
                self.put(left + x * LETTER + right, top + y * LETTER + down, color);
            }
        }
    }
}

impl Map {
    /// An empty one, `size` blocks wide and high; `corner` is its northwestern block, x and z.
    pub fn new(corner: (i32, i32), size: usize) -> Self {
        let columns = vec![Column::default(); size * size];
        Self {
            corner,
            size,
            columns,
        }
    }

    /// Its northwestern block, x and z.
    pub const fn corner(&self) -> (i32, i32) {
        self.corner
    }

    /// Blocks from one side to the other.
    pub const fn size(&self) -> usize {
        self.size
    }

    fn place(&self, (x, z): (i32, i32)) -> Option<usize> {
        let inside = |at: i32, from: i32| usize::try_from(i64::from(at) - i64::from(from)).ok();
        let (x, z) = (inside(x, self.corner.0)?, inside(z, self.corner.1)?);
        (x < self.size && z < self.size).then_some(z * self.size + x)
    }

    /// Whether a block column is on it.
    pub fn has(&self, at: (i32, i32)) -> bool {
        self.place(at).is_some()
    }

    /// Notes what one sees of a column. Outside it is left out.
    pub fn put(&mut self, at: (i32, i32), column: Column) {
        if let Some(place) = self.place(at)
            && let Some(old) = self.columns.get_mut(place)
        {
            *old = column;
        }
    }

    /// Pixels for each block.
    pub const fn scale(&self) -> usize {
        let scale = MOST / self.size;
        if scale > 16 {
            16
        } else if scale == 0 {
            1
        } else {
            scale
        }
    }

    /// Blocks between two lines: so that there are 4 to 8.
    pub const fn grid(&self) -> usize {
        let mut grid = 4;
        while self.size / grid > 8 {
            grid *= 2;
        }
        grid
    }

    fn color(&self, x: usize, z: usize) -> [u8; 3] {
        let at = |z: usize| self.columns.get(z * self.size + x).copied();
        let own = at(z).unwrap_or_default();
        let Some(color) = map_color::of(own.color.into()) else {
            return NOTHING;
        };
        let light: u16 = if u32::from(own.color) == WATER {
            match own.depth {
                0..=2 => 255,
                3..=6 => 225,
                7..=12 => 190,
                _ => 150,
            }
        } else {
            let north = z
                .checked_sub(1)
                .and_then(at)
                .filter(|north| north.color != 0);
            match north.map_or(own.height, |north| north.height) {
                north if own.height > north => 255,
                north if own.height < north => 180,
                _ => 220,
            }
        };
        color.map(|part| u8::try_from(u16::from(part) * light / 255).unwrap_or(u8::MAX))
    }

    /// Where on the picture the upper left pixel of a block is.
    pub fn pixel(&self, (x, z): (i32, i32)) -> (usize, usize) {
        let place = self.place((x, z)).unwrap_or_default();
        let scale = self.scale();
        (
            LEFT + place % self.size * scale,
            TOP + place / self.size * scale,
        )
    }

    /// Draws it as a PNG, with the coordinates above and on the left.
    pub fn draw(&self, marks: &[Mark]) -> io::Result<Vec<u8>> {
        let scale = self.scale();
        let ground = self.size * scale;
        let (width, height) = (LEFT + ground, TOP + ground);
        let mut paper = Paper {
            width,
            pixels: PAPER.repeat(width * height),
        };
        for z in 0..self.size {
            for x in 0..self.size {
                let color = self.color(x, z);
                for part in 0..scale * scale {
                    let (right, down) = (part % scale, part / scale);
                    paper.put(LEFT + x * scale + right, TOP + z * scale + down, color);
                }
            }
        }
        self.lines(&mut paper);
        for mark in marks.iter().filter(|mark| self.has(mark.at)) {
            self.mark(&mut paper, mark);
        }
        encode(&paper, width, height)
    }

    fn lines(&self, paper: &mut Paper) {
        let (scale, grid) = (self.scale(), self.grid());
        let ground = self.size * scale;
        let lines = |corner: i32| {
            let blocks = (corner..).take(self.size).enumerate();
            let step = i32::try_from(grid).unwrap_or(i32::MAX);
            blocks.filter(move |(_, block)| block.rem_euclid(step) == 0)
        };
        paper.write((4, 6), "x", INK);
        paper.write((4, TOP), "z", INK);
        for (place, block) in lines(self.corner.0) {
            let left = LEFT + place * scale;
            for y in TOP..TOP + ground {
                paper.darken(left, y);
            }
            paper.write((left, 6), &block.to_string(), INK);
        }
        for (place, block) in lines(self.corner.1) {
            let top = TOP + place * scale;
            for x in LEFT..LEFT + ground {
                paper.darken(x, top);
            }
            let text = block.to_string();
            let wide = (text.len() * digits::STEP * LETTER).min(LEFT);
            // Not over the z.
            let top = top.max(TOP + (digits::HEIGHT + 2) * LETTER);
            paper.write((LEFT - wide, top), &text, INK);
        }
    }

    fn mark(&self, paper: &mut Paper, mark: &Mark) {
        let (x, y) = self.pixel(mark.at);
        let middle = self.scale() / 2;
        let (x, y) = (x + middle, y + middle);
        for down in 0..11 {
            for right in 0..11 {
                let is_edge = [down, right].iter().any(|at| *at == 0 || *at == 10);
                let color = if is_edge { [255; 3] } else { MARK };
                paper.put(
                    (x + right).saturating_sub(5),
                    (y + down).saturating_sub(5),
                    color,
                );
            }
        }
        let text = mark.number.to_string();
        let at = (x + 8, y.saturating_sub(digits::HEIGHT));
        // A dark edge, so that it can be read on every ground.
        for edge in 0..9 {
            let (left, top) = (
                (at.0 + edge % 3).saturating_sub(1),
                (at.1 + edge / 3).saturating_sub(1),
            );
            paper.write((left, top), &text, INK);
        }
        paper.write(at, &text, [255; 3]);
    }
}

fn encode(paper: &Paper, width: usize, height: usize) -> io::Result<Vec<u8>> {
    let mut file = Vec::new();
    let side = |side: usize| u32::try_from(side).map_err(io::Error::other);
    let mut encoder = png::Encoder::new(&mut file, side(width)?, side(height)?);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer
        .write_image_data(&paper.pixels)
        .map_err(io::Error::other)?;
    writer.finish().map_err(io::Error::other)?;
    Ok(file)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a test stops where something is wrong")]
mod tests {
    use super::*;

    fn lit(color: [u16; 3], light: u16) -> [u8; 3] {
        color.map(|part| u8::try_from(part * light / 255).unwrap())
    }

    fn drawn(map: &Map, marks: &[Mark]) -> (usize, Vec<u8>) {
        let file = map.draw(marks).unwrap();
        let mut reader = png::Decoder::new(io::Cursor::new(file))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        (info.width as usize, pixels)
    }

    #[test]
    fn a_map_shows_each_block_where_it_is() {
        let mut map = Map::new((-64, 32), 128);
        let grass = |height| Column {
            color: 1,
            depth: 0,
            height,
        };
        for x in -64..64 {
            for z in 32..160 {
                map.put((x, z), grass(60));
            }
        }
        map.put(
            (3, 41),
            Column {
                color: 12,
                depth: 9,
                height: 59,
            },
        );
        map.put((5, 41), grass(61));
        map.put((200, 41), grass(61));
        assert_eq!((map.scale(), map.grid()), (8, 16));
        assert!(map.has((-64, 32)) && !map.has((64, 32)) && !map.has((-65, 32)));

        let mark = Mark {
            at: (40, 100),
            number: 1,
        };
        let (width, pixels) = drawn(&map, &[mark]);
        let color = |at: (i32, i32)| {
            let (x, y) = map.pixel(at);
            let place = ((y + 4) * width + x + 4) * 3;
            pixels.get(place..place + 3).unwrap().to_vec()
        };
        assert_eq!(width, LEFT + 1024);
        assert_eq!(color((3, 41)), lit([0x40, 0x40, 0xff], 190));
        assert_eq!(color((5, 41)), [0x7f, 0xb2, 0x38]);
        // Lower than what is north of it.
        assert_eq!(color((5, 42)), lit([0x7f, 0xb2, 0x38], 180));
        assert_eq!(color(mark.at), MARK);
    }

    #[test]
    fn the_largest_and_the_smallest_map_can_be_drawn() {
        for size in [1, 16, 100, 512] {
            let map = Map::new((i32::MAX - 600, i32::MIN), size);
            let (width, _) = drawn(
                &map,
                &[Mark {
                    at: (i32::MAX - 600, i32::MIN),
                    number: 12,
                }],
            );
            assert!(width <= LEFT + MOST, "{size}");
        }
    }
}
