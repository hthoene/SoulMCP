//! What a single key may do.

use std::collections::BTreeSet;

use crate::key::Key;
use crate::level::Levels;
use crate::lock::Lock;
use crate::node::{Entry, FUNCTION, PRIVATE, Rules, WORLD, above};

/// What functions that run commands begin with.
const RUNS: &str = "soulmcp.fn.command.";
/// Functions that need any command to be free: what a data pack does the server does.
const FREE: [&str; 2] = ["soulmcp.fn.datapacks.switch", "soulmcp.fn.datapacks.write"];
/// Functions that are there only while the owner has opened the plain interfaces of plugins.
const PLAIN: [&str; 2] = ["soulmcp.fn.plugins.api-call", "soulmcp.fn.plugins.api-list"];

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
    /// It runs commands, and the key may run none.
    NoCommand,
    /// It is there only while this setting is on.
    Setting(&'static str),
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
    /// Whether the settings let it run any command, if it has the right.
    is_free: bool,
    /// Whether the settings open the plain interfaces of plugins.
    is_plain: bool,
}

impl Rights {
    /// Those of a key. A level that does not exist allows nothing.
    /// `is_free` is [`Commands::free`](crate::settings::Commands::free) of the settings, and
    /// `is_plain` [`Functions::interfaces`](crate::settings::Functions::interfaces).
    pub fn of(key: &Key, levels: &Levels, is_free: bool, is_plain: bool) -> Self {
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
            is_free,
            is_plain,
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
                } else if node.starts_with(RUNS) && !self.runs_commands(self.is_free) {
                    Answer::NoCommand
                } else if FREE.contains(&node) && !self.is_free {
                    Answer::Setting("commands.free")
                } else if FREE.contains(&node) && !self.runs_commands(true) {
                    Answer::NoCommand
                } else if PLAIN.contains(&node) && !self.is_plain {
                    Answer::Setting("functions.interfaces")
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

    /// Whether no world is closed to it, also none whose name nobody knows.
    pub fn may_touch_all(&self) -> bool {
        let is_closed = |entry: &Entry| !entry.allows() && entry.whole().starts_with(WORLD);
        let is_open = self.worlds.is_none() && self.rules.allow(&format!("{WORLD}?"));
        is_open && !self.rules.iter().any(is_closed)
    }

    /// Whether it has a right to a page of a plugin, one beginning with [`PAGE`](crate::node::PAGE).
    /// A key that a player has made has only those they hold themself.
    pub fn may_page(&self, node: &str) -> bool {
        let entry = self.rules.decide(node).filter(|entry| entry.allows());
        let is_held = |entry: &Entry| {
            let ceiling = self.ceiling.as_ref();
            ceiling.is_none_or(|ceiling| ceiling.contains(&entry.whole()))
        };
        entry.is_some_and(is_held)
    }

    /// The entry that decides about a right beside the functions.
    pub fn decide(&self, node: &str) -> Option<&Entry> {
        self.rules.decide(node)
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

#[cfg(test)]
impl Rights {
    /// Those of a key with these entries alone.
    pub(crate) fn with(entries: &[&str]) -> Self {
        let entries = entries.iter().map(|text| Entry::parse(text).unwrap());
        Self {
            rules: Rules::new(entries),
            ..Self::default()
        }
    }
}
