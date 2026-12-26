//! The one part of a world in which a key may build.

use std::fmt;

/// As far as worlds go.
pub const EDGE: i32 = 30_000_000;

/// A box of blocks in one world. Both corners belong to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    /// The world, by the name server owners use.
    pub world: String,
    /// The lowest x, y and z.
    pub from: [i32; 3],
    /// The highest ones.
    pub to: [i32; 3],
}

impl Area {
    /// From any two opposite corners. `None` if they or the name are none.
    pub fn new(world: &str, one: [i32; 3], other: [i32; 3]) -> Option<Self> {
        let is_name = !world.is_empty() && !world.contains('*');
        let is_there = |at: &i32| (-EDGE..=EDGE).contains(at);
        if !is_name || !one.iter().chain(&other).all(is_there) {
            return None;
        }
        let ([x, y, z], [a, b, c]) = (one, other);
        Some(Self {
            world: world.to_owned(),
            from: [x.min(a), y.min(b), z.min(c)],
            to: [x.max(a), y.max(b), z.max(c)],
        })
    }

    /// Whether a block belongs to it.
    pub fn has(&self, world: &str, at: [i32; 3]) -> bool {
        let mut along = at.iter().zip(self.from.iter().zip(&self.to));
        self.world == world && along.all(|(at, (from, to))| (from..=to).contains(&at))
    }

    /// Whether all of another one belongs to it.
    pub fn holds(&self, other: &Self) -> bool {
        self.has(&other.world, other.from) && self.has(&other.world, other.to)
    }
}

impl fmt::Display for Area {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ([x, y, z], [a, b, c]) = (self.from, self.to);
        write!(f, "{x} {y} {z} to {a} {b} {c} in {}", self.world)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_corners_belong_to_an_area_and_nothing_else() {
        let area = Area::new("a", [5, 70, -3], [-5, 60, 3]).unwrap();
        assert_eq!((area.from, area.to), ([-5, 60, -3], [5, 70, 3]));
        assert!(area.has("a", [-5, 60, -3]) && area.has("a", [5, 70, 3]));
        assert!(!area.has("a", [6, 70, 3]) && !area.has("a", [0, 59, 0]));
        assert!(!area.has("b", [0, 65, 0]));
        let part = |to| Area::new("a", [0, 60, 0], to).unwrap();
        assert!(area.holds(&area) && area.holds(&part([5, 61, 3])));
        assert!(!area.holds(&part([5, 61, 4])));
        assert!(Area::new("a_*", [0; 3], [0; 3]).is_none());
        assert!(Area::new("a", [i32::MIN; 3], [0; 3]).is_none());
    }
}
