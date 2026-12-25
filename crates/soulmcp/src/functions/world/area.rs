//! A box of blocks, read chunk by chunk beside the ticks.

use std::ops::RangeInclusive;

use soulkit_server::sdk::chunk::{ChunkRead, ChunkSection, ChunkSections};
use soulkit_server::sdk::{BlockPos, ErrorCode, World};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::heights;
use super::super::tick::failed;

/// As far as worlds go.
const EDGE: i32 = 30_000_000;

/// A box with both corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// The lowest x, y and z.
    pub from: [i32; 3],
    /// The highest ones.
    pub to: [i32; 3],
}

/// The part of a section that lies in the box.
pub struct Part {
    /// The lowest block of the section.
    pub corner: [i32; 3],
    /// The places in the section, 0 to 15.
    inside: [RangeInclusive<usize>; 3],
}

impl Part {
    /// Every place in it as x, y, z in the section, with its index in the blocks.
    pub fn places(&self) -> impl Iterator<Item = ([usize; 3], usize)> + '_ {
        let [xs, ys, zs] = &self.inside;
        ys.clone().flat_map(move |y| {
            zs.clone().flat_map(move |z| {
                xs.clone()
                    .map(move |x| ([x, y, z], (y << 8) | (z << 4) | x))
            })
        })
    }
}

impl Area {
    /// From any two opposite corners.
    pub fn new(one: BlockPos, other: BlockPos) -> Self {
        let (one, other) = ([one.x, one.y, one.z], [other.x, other.y, other.z]);
        let pairs = |pick: fn(i32, i32) -> i32| {
            let mut corner = [0; 3];
            for ((out, one), other) in corner.iter_mut().zip(one).zip(other) {
                *out = pick(one, other);
            }
            corner
        };
        Self {
            from: pairs(i32::min),
            to: pairs(i32::max),
        }
    }

    /// Blocks along x, y and z.
    pub fn size(&self) -> [u64; 3] {
        let mut size = [0; 3];
        for ((size, from), to) in size.iter_mut().zip(self.from).zip(self.to) {
            *size = u64::from(to.abs_diff(from)) + 1;
        }
        size
    }

    /// Refuses what leaves the world.
    pub fn is_in(&self, world: World) -> Result<(), Stop> {
        let heights = heights(world)?;
        let ([west, low, north], [east, high, south]) = (self.from, self.to);
        if low < heights.0 || high > heights.1 {
            let (low, high) = heights;
            let why = format!("This world goes from y {low} to {high}; the box leaves it.");
            return Err(Stop::Refused(why));
        }
        if west.min(north) < -EDGE || east.max(south) > EDGE {
            return Err(Stop::Refused(format!(
                "Worlds end {EDGE} blocks from the middle."
            )));
        }
        Ok(())
    }

    /// Shows every section of the box, and answers how many chunks nobody has been to yet: looking
    /// does not make them. Only one row of chunks is in memory at a time.
    pub fn read(
        &self,
        call: &Call<'_>,
        world: World,
        mut see: impl FnMut(&Part, &ChunkSection),
    ) -> Result<u32, Stop> {
        self.read_chunks(call, world, ChunkRead::new(), |[x, z], chunk| {
            for section in chunk {
                let corner = [x * 16, section.y() * 16, z * 16];
                see(&self.part(corner), section);
            }
            Ok(())
        })
    }

    /// The same chunk by chunk, with what else is to be read. Block entities are those of the
    /// whole chunk, also outside of the box.
    pub fn read_chunks(
        &self,
        call: &Call<'_>,
        world: World,
        what: ChunkRead,
        mut see: impl FnMut([i32; 2], &ChunkSections) -> Result<(), Stop>,
    ) -> Result<u32, Stop> {
        let ([west, low, north], [east, high, south]) = (self.from, self.to);
        let (mut missing, mut buffer) = (0, ChunkSections::new());
        for z in (north >> 4)..=(south >> 4) {
            call.go_on()?;
            let row: Vec<_> = ((west >> 4)..=(east >> 4)).map(|x| (x, z)).collect();
            let copies = world.capture_chunks(&row).map_err(failed)?;
            for ((x, z), copy) in row.into_iter().zip(copies) {
                match copy.read((low >> 4)..=(high >> 4), what, &mut buffer) {
                    Ok(()) => see([x, z], &buffer)?,
                    Err(error) if error.code() == ErrorCode::NotFound => missing += 1,
                    Err(error) => return Err(failed(error)),
                }
            }
        }
        Ok(missing)
    }

    /// Whether a block is in it.
    pub fn has(&self, at: BlockPos) -> bool {
        let axes = [at.x, at.y, at.z].into_iter().zip(self.from).zip(self.to);
        axes.into_iter()
            .all(|((at, from), to)| (from..=to).contains(&at))
    }

    /// The part of a section, by the lowest block of that.
    pub fn part(&self, corner: [i32; 3]) -> Part {
        let along = |axis: usize| {
            let [corner, from, to] = [corner, self.from, self.to]
                .map(|place| place.get(axis).copied().unwrap_or_default());
            let place = |at: i32| usize::try_from((at - corner).clamp(0, 15)).unwrap_or_default();
            place(from)..=place(to)
        };
        Part {
            corner,
            inside: [along(0), along(1), along(2)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_has_both_corners() {
        let at = |x, y, z| BlockPos { x, y, z };
        let area = Area::new(at(5, 70, -1), at(-3, 64, 17));
        assert_eq!((area.from, area.to), ([-3, 64, -1], [5, 70, 17]));
        assert_eq!(area.size(), [9, 7, 19]);
        // The sections of the box together have exactly its blocks.
        let mut blocks = 0;
        for x in [-16, 0] {
            for z in [-16, 0, 16] {
                blocks += area.part([x, 64, z]).places().count();
            }
        }
        assert_eq!(blocks, 9 * 7 * 19);
        let one = Area::new(at(-1, -1, -1), at(-1, -1, -1));
        let part = one.part([-16, -16, -16]);
        assert_eq!(part.places().collect::<Vec<_>>(), [([15; 3], 4095)]);
    }
}
