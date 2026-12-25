//! What a single key may do.

use std::collections::BTreeSet;

use crate::key::Key;
use crate::level::Levels;
use crate::lock::Lock;
use crate::node::{Entry, FUNCTION, PRIVATE, Rules, WORLD, above};

/// Who has the last word about a right, and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The key may do it, by this entry.
    Yes(Entry),
    /// `functions.off` of the settings switches it off for all keys, by this entry.
    Off(Entry),
    /// The key may not: by this entry, or because none allows it.
    Key(Option<Entry>),
    /// The player who has made the key could not do it themself.
    Ceiling,
}

impl Answer {
    /// Whether the key may do it.
    pub const fn is_yes(&self) -> bool {
        matches!(self, Self::Yes(_))
    }
}

/// The rights of a key: those of its level and its own.
#[derive(Clone, Debug, Default)]
pub struct Rights {
    rules: Rules,
    ceiling: Option<BTreeSet<String>>,
    /// The worlds the key itself names. Both they and the rules have to allow a world.
    worlds: Option<Rules>,
    /// Whether private data are open to it whatever the rules say.
    is_private_open: bool,
}

impl Rights {
    /// Those of a key. A level that does not exist allows nothing.
    pub fn of(key: &Key, levels: &Levels) -> Self {
        let level = levels.get(&key.level).unwrap_or_default();
        let world = |world: &String| Entry::parse(&format!("{WORLD}{world}")).ok();
        let worlds = key.worlds.as_ref();
        Self {
            rules: Rules::new(above(&key.rights, level)),
            ceiling: key
                .ceiling
                .as_ref()
                .map(|nodes| nodes.iter().cloned().collect()),
            worlds: worlds.map(|worlds| Rules::new(worlds.iter().filter_map(world))),
            is_private_open: key.lifted.contains(&Lock::Private),
        }
    }

    /// Whether the key has a right, and by what. `off` are the functions no key has.
    pub fn ask(&self, node: &str, off: &Rules) -> Answer {
        if let Some(entry) = off.decide(node) {
            return Answer::Off(entry.clone());
        }
        match self.rules.decide(node) {
            Some(entry) if entry.allows() => {
                let is_function = node.starts_with(FUNCTION);
                let is_above = |ceiling: &BTreeSet<String>| is_function && !ceiling.contains(node);
                if self.ceiling.as_ref().is_some_and(is_above) {
                    Answer::Ceiling
                } else {
                    Answer::Yes(entry.clone())
                }
            }
            entry => Answer::Key(entry.cloned()),
        }
    }

    /// Whether it may touch a world, by the name server owners use, such as `world_nether`.
    pub fn may_touch(&self, world: &str) -> bool {
        let node = format!("{WORLD}{world}");
        let named = self
            .worlds
            .as_ref()
            .is_none_or(|worlds| worlds.allow(&node));
        named && self.rules.allow(&node)
    }

    /// The entries of the level and the key.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.rules.iter()
    }

    /// Whether it has a right beside the functions.
    pub fn allow(&self, node: &str) -> bool {
        self.is_private_open && node == PRIVATE || self.rules.allow(node)
    }

    /// Whether it may see private data of players.
    pub fn sees_private(&self) -> bool {
        self.allow(PRIVATE)
    }
}
