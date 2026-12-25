//! How an agent sees its functions: all of them, or a few and a way to the others.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use soulkit_api::tools::{Class, Tool, json as data};

use crate::key::{Confirm, Listing};
use crate::register::Function;
use crate::view::View;

/// The function that searches.
pub const FIND: &str = "find_functions";
/// The functions that call another one, each of a class of its own, so that a program can ask its
/// user only for the others.
pub const DOORS: [(&str, Class); 3] = [
    ("read_function", Class::Read),
    ("change_function", Class::Change),
    ("danger_function", Class::Danger),
];

/// The field that asks a function to say only what it would do, if it can.
pub const PREVIEW: &str = "preview";

/// Up to so many functions there is nothing to search for.
const FEW: usize = 30;
/// Different words of a search that are looked at.
const MOST_WORDS: usize = 40;
/// Functions a search answers.
const MOST_FOUND: usize = 8;
/// Those of the short list, which are needed all the time.
const ALWAYS: [&str; 8] = [
    "jobs.wait",
    "me",
    "players.list",
    "server.crowded",
    "server.status",
    "world.map",
    "worlds.get",
    "worlds.list",
];
/// Programs that load the description of a function only when they need it.
const LOADS_LATER: [&str; 1] = ["claude-code"];

/// Words people and models use for the same thing. Their forms count too: `ban` is also `banned`.
const SAME: [&[&str]; 33] = [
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
    &["set", "change", "edit", "modify"],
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
    &["item", "drop", "dropped"],
    &[
        "log", "console", "error", "warning", "wrong", "crash", "broke", "fail",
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
    &["whitelist", "invite", "join"],
    &["memory", "ram", "heap"],
    &["plugin", "mod", "extension"],
    &["house", "building", "schematic", "structure"],
    &["cancel", "abort", "stop"],
];

/// Words that say nothing about what somebody wants.
const EMPTY: [&str; 80] = [
    "a",
    "after",
    "again",
    "all",
    "an",
    "and",
    "any",
    "anything",
    "are",
    "as",
    "at",
    "be",
    "before",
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
    "in",
    "into",
    "is",
    "it",
    "its",
    "let",
    "may",
    "me",
    "more",
    "my",
    "need",
    "no",
    "not",
    "now",
    "of",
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
    "up",
    "want",
    "was",
    "we",
    "what",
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

/// Whether this name is one of the ways to other functions, so that no plugin can have it.
pub fn is_door(called: &str) -> bool {
    called == FIND || DOORS.iter().any(|(door, _)| *door == called)
}

/// Whether a program sees only a few of the functions. `client` is what it calls itself.
pub fn is_short(view: &View, client: Option<&str>) -> bool {
    match view.key.listing {
        Listing::Short => true,
        Listing::All => false,
        Listing::Auto => {
            let client = client.unwrap_or_default().to_ascii_lowercase();
            let loads_later = LOADS_LATER.iter().any(|known| client.starts_with(known));
            !loads_later && view.functions().count() > FEW
        }
    }
}

/// What `tools/list` answers.
pub fn list(view: &View, is_short: bool) -> Vec<Value> {
    let all = view.functions();
    if !is_short {
        return all.map(|function| described(function, view)).collect();
    }
    let few = all.filter(|function| ALWAYS.contains(&function.name.as_str()));
    let mut few: Vec<_> = few.map(|function| described(function, view)).collect();
    few.push(json!({
        "name": FIND,
        "description": "Searches the functions of this server, also those of its plugins, and \
            answers how to call them. Use it whenever no function in your list fits: there are \
            many more than you see.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "what": {
                    "type": "string",
                    "description": "What you want to do, in a few English words: ban player.",
                },
                "group": {
                    "type": "string",
                    "description": "Only functions of this group or plugin, for example players.",
                },
            },
            "required": ["what"],
            "additionalProperties": false,
        },
        "annotations": { "readOnlyHint": true, "openWorldHint": false },
    }));
    few.extend(DOORS.iter().map(|(door, class)| {
        let what = match class {
            Class::Read => "that only reads",
            Class::Change => "that changes something",
            _ => "that destroys, stops or gives power",
        };
        json!({
            "name": door,
            "description": format!("Calls a function {what}, found with {FIND}."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Its name, for example shop_price." },
                    "input": { "type": "object", "description": "Its fields." },
                },
                "required": ["name"],
                "additionalProperties": false,
            },
            "annotations": annotations(class),
        })
    }));
    few
}

fn annotations(class: &Class) -> Value {
    json!({
        "readOnlyHint": *class == Class::Read,
        "destructiveHint": *class == Class::Danger,
        "openWorldHint": false,
    })
}

/// Whether nobody is ever asked about a function: with it an agent only stops what it has begun.
pub fn never_asks(function: &Function) -> bool {
    function.plugin.is_none() && function.name == "jobs.cancel"
}

/// Whether a function promises agents the fields of its answer. The others may answer that a person
/// is asked or that it takes long, which their schema does not know.
pub const fn promises_output(tool: &Tool) -> bool {
    matches!(tool.class, Class::Read) && !tool.long
}

/// Whether a person is asked before a function runs, whatever has happened before.
pub fn asks_always(confirm: Confirm, function: &Function) -> bool {
    let class = &function.tool.class;
    match confirm {
        _ if never_asks(function) => false,
        Confirm::Never => false,
        Confirm::All => *class != Class::Read,
        Confirm::Danger | Confirm::AfterForeignText => *class == Class::Danger,
    }
}

fn text(function: &Function, view: &View) -> String {
    let mut text = function.tool.text.clone();
    if asks_always(view.key.confirm, function) {
        text.push_str(" A person has to agree first.");
    } else if function.tool.long {
        text.push_str(" If it takes long, you get a job number for jobs_wait.");
    }
    text
}

/// What a function takes, with the wish for a preview if it knows that.
fn input(function: &Function) -> Value {
    let mut schema = data::from_data(function.tool.input.data().clone());
    if function.tool.preview {
        schema["properties"][PREVIEW] = json!({
            "type": "boolean", "description": "Only say what would happen, and do nothing.",
        });
    }
    schema
}

/// A function as MCP describes it.
fn described(function: &Function, view: &View) -> Value {
    let tool = &function.tool;
    let mut value = json!({
        "name": function.called,
        "description": text(function, view),
        "inputSchema": input(function),
        "annotations": annotations(&tool.class),
    });
    if let Some(title) = &tool.title {
        value["title"] = title.as_str().into();
    }
    if promises_output(tool) {
        value["outputSchema"] = data::from_data(tool.output.data().clone());
    }
    value
}

/// A word without its ending, such that its forms are the same: worlds, banned, protects.
fn stem(word: &str) -> String {
    const ENDINGS: [(&str, &str); 6] = [
        ("ies", "y"),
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

/// Where the words of a function stand, each with its stem.
struct Known<'a> {
    function: &'a Function,
    /// How much a word counts there: most in the name, least in the fields.
    places: [(f64, Vec<(String, String)>); 5],
}

impl<'a> Known<'a> {
    fn of(function: &'a Function) -> Self {
        let tool = &function.tool;
        let of = |text: &str| -> Vec<_> { words(text).map(|word| (stem(&word), word)).collect() };
        let own = function.name.split_once('.').map_or("", |(_, own)| own);
        let schema = data::from_data(tool.input.data().clone());
        let mut fields = String::new();
        for (name, field) in schema["properties"].as_object().into_iter().flatten() {
            let about = field["description"].as_str().unwrap_or_default();
            let words = field["enum"].as_array().into_iter().flatten();
            let words: Vec<_> = words.filter_map(Value::as_str).collect();
            fields = format!("{fields} {name} {about} {}", words.join(" "));
        }
        let places = [
            (3.0, of(own)),
            (3.0, of(function.group())),
            (4.0, of(tool.title.as_deref().unwrap_or_default())),
            (3.0, of(&tool.text)),
            (1.0, of(&fields)),
        ];
        Self { function, places }
    }

    /// How well a word fits.
    fn weight(&self, word: &str) -> f64 {
        let stem = stem(word);
        let fits = |(known_stem, known): &(String, String)| {
            if known == word {
                1.0
            } else if *known_stem == stem {
                0.9
            } else if is_akin(known, word) || stem.len() > 2 && known.contains(&stem) {
                0.5
            } else {
                0.0
            }
        };
        let best = |known: &[(String, String)]| known.iter().map(fits).fold(0.0, f64::max);
        let places = self.places.iter();
        places.map(|(weight, known)| weight * best(known)).sum()
    }
}

/// Searches the functions of a key, the best ones first.
pub fn search<'a>(view: &'a View, what: &str, group: Option<&str>) -> Vec<&'a Function> {
    let is_in = |function: &&Function| group.is_none_or(|group| function.group() == group);
    let functions: Vec<_> = view.functions().filter(is_in).map(Known::of).collect();
    let mut points: BTreeMap<usize, f64> = BTreeMap::new();
    // What is said twice counts once.
    let says_something = |word: &String| {
        let is_number = word.chars().all(|c| c.is_ascii_digit());
        word.chars().count() > 1 && !is_number && !EMPTY.contains(&word.as_str())
    };
    let typed: BTreeSet<_> = words(what).filter(says_something).collect();
    let is_weak = |word: &str| WEAK.iter().any(|weak| stem(weak) == stem(word));
    let is_only_weak = typed.iter().all(|word| is_weak(word));
    for typed in typed.iter().take(MOST_WORDS) {
        let own = stem(typed);
        let same = SAME
            .iter()
            .filter(|same| same.iter().any(|word| stem(word) == own));
        let others: BTreeSet<_> = same.flat_map(|same| same.iter()).collect();
        let others = others.into_iter().filter(|word| stem(word) != own);
        let others = others.map(|word| (0.5, *word));
        let every = std::iter::once((1.0, typed.as_str())).chain(others);
        let mut best = vec![0.0_f64; functions.len()];
        for (counts, word) in every {
            let fits: Vec<_> = functions
                .iter()
                .map(|function| function.weight(word))
                .collect();
            // A word that fits everywhere says little.
            let count = |all: usize| f64::from(u32::try_from(all).unwrap_or(u32::MAX));
            let found = count(fits.iter().filter(|fit| **fit > 0.0).count());
            let rare = (1.0 + count(functions.len()) / (1.0 + found)).ln();
            for (best, fit) in best.iter_mut().zip(fits) {
                *best = best.max(fit * rare * counts);
            }
        }
        let counts = if is_weak(typed) && !is_only_weak {
            0.3
        } else {
            1.0
        };
        for (at, best) in best.into_iter().enumerate().filter(|(_, best)| *best > 0.0) {
            *points.entry(at).or_default() += best * counts;
        }
    }
    let mut found: Vec<_> = points.into_iter().collect();
    found.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    let found = found.into_iter().take(MOST_FOUND);
    found
        .filter_map(|(at, _)| functions.get(at).map(|known| known.function))
        .collect()
}

/// What [`FIND`] answers.
pub fn find(view: &View, what: &str, group: Option<&str>) -> Value {
    let found = search(view, what, group);
    let mut guides = serde_json::Map::new();
    for function in &found {
        if let Some(guide) = view.guide(function.group()) {
            guides.insert(function.group().to_owned(), guide.into());
        }
    }
    let functions: Vec<_> = found
        .iter()
        .map(|function| {
            let doors = DOORS
                .iter()
                .find(|(_, class)| *class == function.tool.class);
            json!({
                "name": function.called,
                "call_with": doors.map_or(DOORS[2].0, |(door, _)| door),
                "description": text(function, view),
                "input": input(function),
            })
        })
        .collect();
    let mut answer = json!({ "functions": functions });
    if !guides.is_empty() {
        answer["guides"] = guides.into();
    }
    if found.is_empty() {
        let mut groups: Vec<_> = view.functions().map(Function::group).collect();
        groups.dedup();
        answer["hint"] = "Nothing fits. Try other words, or one of these groups.".into();
        answer["groups"] = groups.into();
    }
    answer
}
