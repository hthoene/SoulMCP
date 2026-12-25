//! Finds functions by what somebody wants to do: the words of name, title, text and fields, their
//! forms, and a few words for the same thing. All words stand in an index, so that a search looks at
//! those that fit and not at every function.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use soulkit_api::tools::json as data;

use crate::register::Function;
use crate::view::View;

/// Different words of a search that are looked at.
const MOST_WORDS: usize = 40;
/// Functions a search answers.
const MOST_FOUND: usize = 8;

/// Words people and models use for the same thing. Their forms count too: `ban` is also `banned`.
const SAME: [&[&str]; 41] = [
    &[
        "lag",
        "tps",
        "mspt",
        "tick",
        "slow",
        "performance",
        "stutter",
        "freeze",
    ],
    &["player", "user", "online", "who"],
    &["kick", "remove", "throw"],
    &["ban", "banish", "grief", "griefer"],
    &["unban", "pardon", "forgive", "ban"],
    &["world", "dimension"],
    &["picture", "image", "map", "look", "see", "view", "above"],
    &["region", "claim", "protection", "protect"],
    &["price", "cost", "worth", "dear", "cheap", "coin"],
    &["place", "position", "spot", "location", "where"],
    &["owner", "own", "whose", "belong"],
    &["set", "change", "edit", "modify", "expand", "resize"],
    &["set", "fill"],
    &["setting", "config", "option", "configuration"],
    &["delete", "remove", "clear", "rid", "kill", "destroy"],
    &[
        "message",
        "chat",
        "say",
        "tell",
        "talk",
        "announce",
        "broadcast",
    ],
    &["entity", "mob", "animal", "monster", "crowded"],
    &["animal", "cow", "sheep", "pig", "horse", "villager"],
    &["monster", "zombie", "skeleton", "creeper", "spider"],
    &["item", "drop", "dropped"],
    &[
        "log",
        "console",
        "error",
        "exception",
        "warning",
        "wrong",
        "crash",
        "broke",
        "fail",
    ],
    &["backup", "copy", "safety", "snapshot"],
    &["schedule", "daily", "nightly", "every", "regularly", "cron"],
    &["craft", "recipe"],
    &["restart", "reboot"],
    &["undo", "revert", "rollback"],
    &["create", "make", "new", "add"],
    &["weather", "rain", "thunder", "storm"],
    &["job", "task", "running", "progress"],
    &["flat", "even"],
    &["ground", "terrain", "land", "surface"],
    &["height", "high", "tall"],
    &["inventory", "item", "carry", "pocket"],
    &["allowed", "may", "right"],
    &["whitelist", "invite", "join"],
    &["memory", "ram", "heap"],
    &["plugin", "mod", "extension"],
    &["house", "building", "schematic", "structure"],
    &["cancel", "abort", "stop"],
    &["right", "permission"],
    &["block", "chest", "sign"],
];

/// Words that say nothing about what somebody wants.
const EMPTY: [&str; 91] = [
    "a",
    "after",
    "again",
    "all",
    "am",
    "an",
    "and",
    "any",
    "anything",
    "are",
    "as",
    "at",
    "be",
    "been",
    "before",
    "but",
    "by",
    "can",
    "come",
    "did",
    "do",
    "does",
    "everything",
    "for",
    "from",
    "get",
    "go",
    "had",
    "has",
    "have",
    "here",
    "how",
    "i",
    "if",
    "in",
    "into",
    "is",
    "it",
    "its",
    "let",
    "many",
    "may",
    "me",
    "more",
    "much",
    "my",
    "need",
    "no",
    "not",
    "now",
    "of",
    "off",
    "on",
    "or",
    "our",
    "out",
    "please",
    "same",
    "shall",
    "should",
    "show",
    "so",
    "some",
    "somebody",
    "something",
    "than",
    "that",
    "the",
    "their",
    "them",
    "there",
    "they",
    "this",
    "to",
    "too",
    "up",
    "us",
    "want",
    "was",
    "we",
    "were",
    "what",
    "when",
    "which",
    "why",
    "will",
    "with",
    "without",
    "would",
    "you",
    "your",
];

/// Words that say little beside others: players say, make a copy, look whether.
const WEAK: [&str; 17] = [
    "back", "be", "call", "give", "know", "look", "make", "new", "place", "player", "put", "say",
    "see", "tell", "think", "time", "use",
];

/// What a word counts in a further place where it stands.
const REPEATED: f64 = 0.4;
/// What the functions of the server itself count more than those of plugins: whoever means a plugin
/// mostly says a word of it.
const OURS: f64 = 1.15;
/// What a function counts for each better one of the same plugin. Plugins often have ten for the
/// same thing, and an agent shall see that another plugin has one, too.
const AGAIN: f64 = 0.8;
/// How much a word counts in the name, the group, the title, the text and the fields.
const PLACES: [f64; 5] = [3.0, 3.0, 4.0, 3.0, 1.0];

/// A word without its ending, such that its forms are the same: worlds, banned, protects.
fn stem(word: &str) -> String {
    const ENDINGS: [(&str, &str); 6] = [
        ("ies", "i"),
        ("ing", ""),
        ("ed", ""),
        ("es", ""),
        ("s", ""),
        ("e", ""),
    ];
    let cut = |(ending, instead): &(&str, &str)| {
        let start = word.strip_suffix(ending)?;
        let is_word = start.chars().count() > 2 && !(*ending == "s" && start.ends_with('s'));
        is_word.then(|| format!("{start}{instead}"))
    };
    let mut stem = ENDINGS
        .iter()
        .find_map(cut)
        .unwrap_or_else(|| word.to_owned());
    let mut last = stem.chars().rev();
    if let (Some(a), Some(b)) = (last.next(), last.next())
        && a == b
        && stem.chars().count() > 3
        && !"aeiouls".contains(a)
    {
        stem.pop();
    }
    if stem.chars().count() > 3 && stem.ends_with('e') {
        stem.pop();
    }
    if stem.chars().count() > 3 && stem.ends_with('y') {
        stem.pop();
        stem.push('i');
    }
    stem
}

/// Whether two words are close: one begins with the other, or only their ends differ.
fn is_akin(a: &str, b: &str) -> bool {
    let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
    let rest = |word: &str| word.chars().count() - same;
    let is_start = same > 2 && (rest(a) == 0 || rest(b) == 0);
    is_start || same > 4 && rest(a) <= 2 && rest(b) <= 2
}

fn words(text: &str) -> impl Iterator<Item = String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty()).map(str::to_lowercase)
}

/// Where all words of all functions stand.
#[derive(Clone, Debug, Default)]
pub struct Index {
    /// The words in their order, each with a line end behind it.
    text: String,
    words: Vec<Known>,
    /// For each word its functions, one after the other.
    stands: Vec<Stand>,
}

#[derive(Clone, Debug)]
struct Known {
    /// Where it begins in the text.
    start: usize,
    stem: Box<str>,
    /// Where its functions end.
    end: usize,
}

/// A function that has a word, and a bit for each of the [`PLACES`] where it stands.
#[derive(Clone, Copy, Debug)]
struct Stand(u32);

impl Stand {
    fn function(self) -> usize {
        usize::try_from(self.0 >> PLACES.len()).unwrap_or(usize::MAX)
    }

    const fn is_in(self, place: usize) -> bool {
        self.0 >> place & 1 == 1
    }
}

impl Index {
    /// The index of these functions, which are known by their places from then on.
    pub fn of(functions: &[Function]) -> Self {
        let mut found: BTreeMap<String, BTreeMap<u32, u32>> = BTreeMap::new();
        for (at, function) in (0_u32..).zip(functions) {
            let tool = &function.tool;
            let own = function.name.split_once('.').map_or("", |(_, own)| own);
            let schema = data::from_data(tool.input.data().clone());
            let mut fields = String::new();
            for (name, field) in schema["properties"].as_object().into_iter().flatten() {
                let about = field["description"].as_str().unwrap_or_default();
                let words = field["enum"].as_array().into_iter().flatten();
                for word in [name, about]
                    .into_iter()
                    .chain(words.filter_map(Value::as_str))
                {
                    fields.push_str(word);
                    fields.push(' ');
                }
            }
            let title = tool.title.as_deref().unwrap_or_default();
            let texts = [own, function.group(), title, &tool.text, &fields];
            for (place, text) in texts.into_iter().enumerate() {
                for word in words(text) {
                    *found.entry(word).or_default().entry(at).or_default() |= 1 << place;
                }
            }
        }
        let mut index = Self::default();
        for (word, functions) in found {
            let stands = functions.into_iter();
            let stands = stands.map(|(at, places)| Stand(at << PLACES.len() | places));
            index.stands.extend(stands);
            index.words.push(Known {
                start: index.text.len(),
                stem: stem(&word).into(),
                end: index.stands.len(),
            });
            index.text.push_str(&word);
            index.text.push('\n');
        }
        index
    }

    fn word(&self, at: usize) -> &str {
        let start = self.words.get(at).map(|known| known.start);
        let rest = start.and_then(|start| self.text.get(start..));
        rest.and_then(|rest| rest.split('\n').next())
            .unwrap_or_default()
    }

    fn stands(&self, at: usize) -> &[Stand] {
        let end = |at: usize| self.words.get(at).map(|known| known.end);
        let start = at.checked_sub(1).and_then(end).unwrap_or_default();
        let range = start..end(at).unwrap_or_default();
        self.stands.get(range).unwrap_or_default()
    }

    /// The words that fit another one, and how well.
    fn fits(&self, word: &str) -> BTreeMap<usize, f64> {
        /// Letters that words have in common if one of them is a form of the other or akin.
        const SAME_LETTERS: usize = 3;
        let mut fits = BTreeMap::new();
        let own = stem(word);
        let head: String = word.chars().take(SAME_LETTERS).collect();
        let mut at = self.words.partition_point(|known| {
            let rest = self.text.get(known.start..).unwrap_or_default();
            rest.split('\n').next().unwrap_or_default() < head.as_str()
        });
        while let Some(known) = self.words.get(at) {
            let text = self.word(at);
            if !text.starts_with(&head) {
                break;
            }
            if text == word {
                fits.insert(at, 1.0);
            } else if *known.stem == own {
                fits.insert(at, 0.9);
            } else if is_akin(text, word) {
                fits.insert(at, 0.5);
            }
            at += 1;
        }
        if own.len() > 2 {
            for (place, _) in self.text.match_indices(&own) {
                let after = self.words.partition_point(|known| known.start <= place);
                fits.entry(after.saturating_sub(1)).or_insert(0.5);
            }
        }
        fits
    }
}

/// Searches the functions of a key, the best ones first.
pub fn search<'a>(view: &'a View, what: &str, group: Option<&str>) -> Vec<&'a Function> {
    let (index, all) = (view.register().index(), view.register().functions());
    let mut is_there = vec![false; all.len()];
    let mut count = 0.0;
    for at in view.places() {
        let is_in = |function: &Function| group.is_none_or(|group| function.group() == group);
        if all.get(*at).is_some_and(is_in) {
            is_there[*at] = true;
            count += 1.0;
        }
    }
    // What is said twice counts once.
    let says_something = |word: &String| {
        let is_number = word.chars().all(|c| c.is_ascii_digit());
        word.chars().count() > 1 && !is_number && !EMPTY.contains(&word.as_str())
    };
    let typed: BTreeSet<_> = words(what).filter(says_something).collect();
    let is_weak = |word: &str| WEAK.iter().any(|weak| stem(weak) == stem(word));
    let is_only_weak = typed.iter().all(|word| is_weak(word));
    let mut points = vec![0.0; all.len()];
    for typed in typed.iter().take(MOST_WORDS) {
        let own = stem(typed);
        let same = SAME
            .iter()
            .filter(|same| same.iter().any(|word| stem(word) == own));
        let others: BTreeSet<_> = same.flat_map(|same| same.iter()).collect();
        let others = others.into_iter().filter(|word| stem(word) != own);
        let others = others.map(|word| (0.5, *word));
        let every = std::iter::once((1.0, typed.as_str())).chain(others);
        let mut fits = vec![[0.0_f64; PLACES.len()]; all.len()];
        for (counts, word) in every {
            for (at, fit) in index.fits(word) {
                let stands = index.stands(at).iter();
                for stand in stands.filter(|stand| is_there[stand.function()]) {
                    for (place, best) in fits[stand.function()].iter_mut().enumerate() {
                        if stand.is_in(place) {
                            *best = best.max(fit * counts);
                        }
                    }
                }
            }
        }
        // A word that fits everywhere says little, and one that is only akin fits less.
        let best = |fits: &[f64; PLACES.len()]| fits.iter().copied().fold(0.0, f64::max);
        let found: f64 = fits.iter().map(best).sum();
        let rare = (1.0 + count / (1.0 + found)).ln();
        let counts = if is_weak(typed) && !is_only_weak {
            0.3
        } else {
            1.0
        };
        for (points, fits) in points.iter_mut().zip(&fits) {
            *points += weight(fits) * rare * counts;
        }
    }
    let points = points.into_iter().zip(all);
    let points = points.filter(|(points, _)| *points > 0.0);
    first(points.map(|(points, function)| {
        let is_ours = function.plugin.is_none();
        (points * if is_ours { OURS } else { 1.0 }, function)
    }))
}

/// The best functions, but not all of one plugin if others have some that fit nearly as well.
fn first<'a>(points: impl Iterator<Item = (f64, &'a Function)>) -> Vec<&'a Function> {
    let mut left: Vec<_> = points.collect();
    let mut found: Vec<&Function> = Vec::new();
    while found.len() < MOST_FOUND {
        let mut best: Option<(usize, f64)> = None;
        for (at, (points, function)) in left.iter().enumerate() {
            let is_same = |one: &&&Function| one.plugin == function.plugin;
            let known = found.iter().filter(is_same);
            let known = known.filter(|one| one.plugin.is_some());
            let points = known.fold(*points, |points, _| points * AGAIN);
            if best.is_none_or(|(_, most)| points > most) {
                best = Some((at, points));
            }
        }
        let Some((at, _)) = best else { break };
        found.push(left.remove(at).1);
    }
    found
}

/// What a word counts by how well it fits in each place: all in the best one, and a part in the
/// others. A name that is repeated everywhere says no more than one that is there once.
fn weight(fits: &[f64; PLACES.len()]) -> f64 {
    let places = fits.iter().zip(PLACES).map(|(fit, weight)| fit * weight);
    let best = places.clone().fold(0.0, f64::max);
    best + (places.sum::<f64>() - best) * REPEATED
}
