//! Room that all keys share. When it is full, whoever has taken the most of it gives way, so that no
//! key pushes out what belongs to another one.

use std::cmp::Reverse;
use std::collections::BTreeMap;

/// Which one goes so that `adds` can have another one: the oldest of the key that has the most then.
/// `all` are the ids of the keys with what they have; the smaller, the older.
pub fn who_gives_way<'a, T: Copy + Ord>(
    all: impl Iterator<Item = (&'a str, T)>,
    adds: &str,
) -> Option<T> {
    let mut keys = BTreeMap::<&str, (usize, Reverse<T>)>::new();
    for (id, one) in all {
        let own = usize::from(id == adds);
        let (count, oldest) = keys.entry(id).or_insert((own, Reverse(one)));
        *count += 1;
        *oldest = (*oldest).max(Reverse(one));
    }
    keys.into_values().max().map(|(_, Reverse(oldest))| oldest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_has_the_most_gives_way() {
        let all = [("a", 1), ("b", 2), ("b", 3), ("c", 4), ("c", 5)];
        let goes = |adds| who_gives_way(all.into_iter(), adds);
        assert_eq!(
            (goes("d"), goes("c"), goes("a")),
            (Some(2), Some(4), Some(1))
        );
        assert_eq!(who_gives_way([].into_iter(), "a"), None::<u32>);
    }
}
