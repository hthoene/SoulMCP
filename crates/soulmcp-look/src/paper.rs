//! A picture while it is drawn, and as a file.

use std::io;

use crate::digits;

/// How large the numbers are drawn.
pub const LETTER: usize = 2;
pub const PAPER: [u8; 3] = [245, 245, 240];
pub const INK: [u8; 3] = [20, 20, 20];

/// What a picture is drawn on.
pub struct Paper {
    /// Pixels in a row.
    pub width: usize,
    /// Red, green and blue of each, row by row.
    pub pixels: Vec<u8>,
}

impl Paper {
    /// Colours a pixel. Outside is left out.
    pub fn put(&mut self, x: usize, y: usize, [r, g, b]: [u8; 3]) {
        if x >= self.width {
            return;
        }
        let at = (y * self.width + x) * 3;
        if let Some(pixel) = self.pixels.get_mut(at..at + 3) {
            pixel.copy_from_slice(&[r, g, b]);
        }
    }

    /// Makes a pixel half as light.
    pub fn darken(&mut self, x: usize, y: usize) {
        let at = (y * self.width + x) * 3;
        for part in self.pixels.get_mut(at..at + 3).into_iter().flatten() {
            *part /= 2;
        }
    }

    /// Writes a text from its upper left corner.
    pub fn write(&mut self, (left, top): (usize, usize), text: &str, color: [u8; 3]) {
        for (x, y) in digits::pixels(text) {
            for part in 0..LETTER * LETTER {
                let (right, down) = (part % LETTER, part / LETTER);
                self.put(left + x * LETTER + right, top + y * LETTER + down, color);
            }
        }
    }
}

/// The picture as a PNG.
pub fn encode(paper: &Paper, width: usize, height: usize) -> io::Result<Vec<u8>> {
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
