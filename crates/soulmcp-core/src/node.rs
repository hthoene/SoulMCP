//! Rights: their names, and entries that allow or deny some of them.

use std::cmp::Reverse;
use std::fmt::{self, Display};

use soulkit::message::Text;

use crate::commands::{COMMAND, PERMISSION};

/// What the right of each function begins with.
pub const FUNCTION: &str = "soulmcp.fn.";
/// What the right to a world begins with.
pub const WORLD: &str = "soulmcp.world.";
/// What the right to a page of a plugin begins with; `read.shop.items` or `change.shop.items` follows.
pub const PAGE: &str = "soulmcp.page.";
/// What the right to a folder of `files.roots` begins with.
pub const FILES: &str = "soulmcp.files.";
/// The right to the private data of players: addresses, private messages, exact times.
pub const PRIVATE: &str = "soulmcp.see.private";

/// What a right can begin with. There is none for all of them: whoever allows everything would
/// allow private data and commands along with it, unseen.
const AREAS: [&str; 7] = [
    FUNCTION,
    WORLD,
    PAGE,
    "soulmcp.see.",
    COMMAND,
    PERMISSION,
    FILES,
];
const MOST_LETTERS: usize = 200;

/// Rights that are allowed or denied: `players.list`, `players.*`, `-files.*`,
/// `soulmcp.see.private`. What does not begin with `soulmcp.` is a function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The right, or what those it stands for begin with.
    node: String,
    is_group: bool,
    allows: bool,
}

impl Entry {
    /// Reads an entry.
    pub fn parse(text: &str) -> Result<Self, Text> {
        let wrong = || Text {
            key: "right.wrong",
            args: vec![text.chars().take(64).collect()],
        };
        let (allows, name) = match text.strip_prefix('-') {
            Some(name) => (false, name),
            None => (true, text),
        };
        let node = if name.starts_with("soulmcp.") {
            name.to_owned()
        } else {
            format!("{FUNCTION}{name}")
        };
        // The server knows no capitals in commands, and a denied one shall not slip through.
        let node = if node.starts_with(COMMAND) {
            node.to_lowercase()
        } else {
            node
        };
        let (node, is_group) = match node.strip_suffix('*') {
            Some(before) => (before.to_owned(), true),
            None => (node, false),
        };
        let valid = |c: char| c.is_alphanumeric() || "_-.:/".contains(c);
        let area = AREAS.iter().find(|area| node.starts_with(*area));
        let area = area.ok_or_else(wrong)?;
        let rest = node.get(area.len()..).unwrap_or_default();
        let is_named = rest.chars().next().map_or(is_group, char::is_alphanumeric);
        if !is_named || !node.chars().all(valid) || node.len() > MOST_LETTERS {
            return Err(wrong());
        }
        Ok(Self {
            node,
            is_group,
            allows,
        })
    }

    /// The entry that allows exactly this right.
    pub fn allowing(node: impl Into<String>) -> Self {
        Self {
            node: node.into(),
            is_group: false,
            allows: true,
        }
    }

    /// The same rights, denied.
    #[must_use]
    pub fn denying(self) -> Self {
        Self {
            allows: false,
            ..self
        }
    }

    /// Whether it allows, or else denies.
    pub const fn allows(&self) -> bool {
        self.allows
    }

    /// Whether it stands for all rights that begin the same way.
    pub const fn is_group(&self) -> bool {
        self.is_group
    }

    /// Whether it is about this right.
    pub fn is_about(&self, node: &str) -> bool {
        if self.is_group {
            node.starts_with(&self.node)
        } else {
            node == self.node
        }
    }

    /// Whether both are about the same rights, whatever they say about them.
    pub fn is_same(&self, other: &Self) -> bool {
        (self.is_group, &self.node) == (other.is_group, &other.node)
    }

    /// Whether it is about worlds.
    pub fn is_world(&self) -> bool {
        self.node.starts_with(WORLD)
    }

    /// Whether it is about pages of plugins.
    pub fn is_page(&self) -> bool {
        self.node.starts_with(PAGE)
    }

    /// The right with a `*` behind it if it stands for several, as a player holds it.
    pub fn whole(&self) -> String {
        format!("{}{}", self.node, if self.is_group { "*" } else { "" })
    }

    /// The right, or what those it stands for begin with.
    pub fn node(&self) -> &str {
        &self.node
    }

    /// Whether it is about functions, and not about what they may touch.
    pub fn is_function(&self) -> bool {
        self.node.starts_with(FUNCTION)
    }
}

/// Puts entries on top of others, as those of a key on top of its level: what they deny stays
/// denied, even if the ones below name a part of it more exactly, and what they allow counts where
/// the ones below deny the same.
pub fn above(own: &[Entry], below: &[Entry]) -> Vec<Entry> {
    let rules = Rules::new(own.iter().cloned());
    let holds = |entry: &&Entry| {
        let of_own = rules.iter().find(|one| {
            one.is_same(entry) || one.is_about(&entry.node) && (one.is_group || !entry.is_group)
        });
        of_own.is_none_or(|one| one.allows && !one.is_same(entry))
    };
    let below = below.iter().filter(holds);
    below.chain(own).cloned().collect()
}

/// As it is written into `keys.toml`.
impl Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let node = self.node.strip_prefix(FUNCTION).unwrap_or(&self.node);
        let (sign, star) = (if self.allows { "" } else { "-" }, "*");
        write!(f, "{sign}{node}{}", if self.is_group { star } else { "" })
    }
}

/// Entries of several places, asked together: the most exact one decides, and of two that are
/// equally exact the one that denies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules(Vec<Entry>);

impl Rules {
    /// Puts the entries in the order in which they are asked.
    pub fn new(entries: impl IntoIterator<Item = Entry>) -> Self {
        let mut entries: Vec<_> = entries.into_iter().collect();
        entries.sort_by_key(|entry| (entry.is_group, Reverse(entry.node.len()), entry.allows));
        Self(entries)
    }

    /// The entry that decides about a right; `None` if none is about it, which means no.
    pub fn decide(&self, node: &str) -> Option<&Entry> {
        self.0.iter().find(|entry| entry.is_about(node))
    }

    /// Whether a right is allowed.
    pub fn allow(&self, node: &str) -> bool {
        self.decide(node).is_some_and(Entry::allows)
    }

    /// The entries.
    pub fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use soulkit::testing::Rng;

    use super::*;

    fn rules(entries: &[&str]) -> Rules {
        Rules::new(entries.iter().map(|text| Entry::parse(text).unwrap()))
    }

    #[test]
    fn the_more_exact_entry_decides_and_no_wins_a_tie() {
        // Entries, a right, and whether it is allowed.
        let cases: &[(&[&str], &str, bool)] = &[
            (&[], "soulmcp.fn.players.list", false),
            (&["players.list"], "soulmcp.fn.players.list", true),
            (&["players.list"], "soulmcp.fn.players.lists", false),
            (
                &["players.*", "-players.kick"],
                "soulmcp.fn.players.kick",
                false,
            ),
            (
                &["players.*", "-players.kick"],
                "soulmcp.fn.players.ban",
                true,
            ),
            (
                &["-players.*", "players.kick"],
                "soulmcp.fn.players.kick",
                true,
            ),
            (
                &["*", "-files.*", "files.read"],
                "soulmcp.fn.files.read",
                true,
            ),
            (
                &["*", "-files.*", "files.read"],
                "soulmcp.fn.files.write",
                false,
            ),
            (&["*", "-files.*", "files.read"], "soulmcp.fn.me", true),
            (
                &["files.read", "-files.read"],
                "soulmcp.fn.files.read",
                false,
            ),
            (&["-files.*", "files.*"], "soulmcp.fn.files.read", false),
            (&["*"], PRIVATE, false),
            (&["*"], "soulmcp.command.ban", false),
            (&["*"], "soulmcp.world.world", false),
            (&["soulmcp.see.private"], PRIVATE, true),
            (&["soulmcp.world.event_*"], "soulmcp.world.event_1", true),
            (&["soulmcp.world.event_*"], "soulmcp.world.creative", false),
        ];
        for (entries, node, expected) in cases {
            assert_eq!(rules(entries).allow(node), *expected, "{entries:?} {node}");
        }
    }

    #[test]
    fn what_a_key_says_counts_more_than_its_level() {
        // Entries of the key, those of its level, a function, and whether it is allowed.
        let cases: &[(&[&str], &[&str], &str, bool)] = &[
            (&["-players.*"], &["players.list"], "players.list", false),
            (&["-*"], &["players.*", "me"], "players.list", false),
            (&["-*", "me"], &["players.*", "me"], "me", true),
            (&["-players.kick"], &["players.*"], "players.list", true),
            (&["-players.kick"], &["players.*"], "players.kick", false),
            (&["players.kick"], &["-players.kick"], "players.kick", true),
            (&["players.*"], &["-players.kick"], "players.kick", false),
            (
                &["-pl*", "players.*"],
                &["players.kick"],
                "players.kick",
                true,
            ),
        ];
        for (own, below, name, expected) in cases {
            let entries = |all: &[&str]| -> Vec<_> {
                all.iter().map(|text| Entry::parse(text).unwrap()).collect()
            };
            let rules = Rules::new(above(&entries(own), &entries(below)));
            let node = format!("{FUNCTION}{name}");
            assert_eq!(rules.allow(&node), *expected, "{own:?} {below:?} {name}");
        }
    }

    #[test]
    fn entries_come_back_as_they_were_written() {
        for text in ["*", "-files.*", "players.list", "soulmcp.see.private"] {
            assert_eq!(Entry::parse(text).unwrap().to_string(), text);
        }
        let long = Entry::parse("soulmcp.fn.players.list").unwrap();
        assert_eq!(long.to_string(), "players.list");
        for text in [
            "",
            "-",
            "soulmcp.*",
            "soulmcp.fn.",
            "a*b",
            "a b",
            "--a*",
            "soulmcp.x.y",
        ] {
            assert!(Entry::parse(text).is_err(), "{text}");
        }
    }

    /// The order of the entries saves asking all of them; this asks all.
    #[test]
    fn the_order_gives_the_same_as_looking_at_all() {
        let mut rng = Rng::new(7);
        let words = ["a", "a.b", "a.b.c", "a.bc", "*", "a.*", "a.b.*", "a.b*"];
        for round in 0..2000 {
            let entries: Vec<_> = (0..rng.below(6))
                .map(|_| {
                    let word = rng.pick(&words).unwrap();
                    let sign = if rng.below(2) == 0 { "-" } else { "" };
                    Entry::parse(&format!("{sign}{word}")).unwrap()
                })
                .collect();
            let node = format!(
                "{FUNCTION}{}",
                rng.pick(&["a", "a.b", "a.b.c", "a.bc"]).unwrap()
            );
            let about = entries.iter().filter(|entry| entry.is_about(&node));
            let weight = |entry: &Entry| {
                if entry.is_group {
                    entry.node.len()
                } else {
                    usize::MAX
                }
            };
            let most = about.clone().map(weight).max();
            let expected = most.is_some_and(|most| {
                let mut best = about.filter(|entry| weight(entry) == most);
                best.all(Entry::allows)
            });
            assert_eq!(
                Rules::new(entries.clone()).allow(&node),
                expected,
                "{round}: {entries:?}"
            );
        }
    }
}
