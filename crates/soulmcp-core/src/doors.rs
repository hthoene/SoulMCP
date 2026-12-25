//! How an agent sees its functions: all of them, or a few and a way to the others.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use soulkit_api::tools::{Class, json as data};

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

/// Words people and models use for the same thing.
const SAME: [&[&str]; 14] = [
    &["lag", "tps", "mspt", "tick", "slow", "performance"],
    &["player", "players", "user", "online", "who"],
    &["kick", "remove", "throw"],
    &["ban", "block", "banish"],
    &["world", "worlds", "dimension", "map"],
    &["picture", "image", "map", "look", "see", "view"],
    &["region", "claim", "protection", "protect"],
    &["price", "cost", "worth"],
    &["place", "position", "spot", "location", "where"],
    &["owner", "owners", "owns", "whose", "belongs"],
    &["set", "change", "edit", "modify"],
    &["delete", "remove", "clear"],
    &["message", "chat", "say", "tell"],
    &[
        "entity", "entities", "mob", "mobs", "animal", "animals", "crowded",
    ],
];

/// Words that say nothing about what somebody wants.
const EMPTY: [&str; 16] = [
    "a", "an", "and", "at", "by", "for", "from", "in", "is", "of", "or", "the", "this", "to",
    "which", "with",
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

/// Whether a person is asked before a function of this class runs, whatever has happened before.
pub fn asks_always(confirm: Confirm, class: &Class) -> bool {
    match confirm {
        Confirm::Never => false,
        Confirm::All => *class != Class::Read,
        Confirm::Danger | Confirm::AfterForeignText => *class == Class::Danger,
    }
}

fn text(function: &Function, view: &View) -> String {
    let text = &function.tool.text;
    if asks_always(view.key.confirm, &function.tool.class) {
        return format!("{text} A person has to agree first.");
    }
    text.clone()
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
    // The others may answer that a person is asked, which their schema does not know.
    if tool.class == Class::Read {
        value["outputSchema"] = data::from_data(tool.output.data().clone());
    }
    value
}

/// Whether two words are forms of one: region and regions, protects and protected.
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

/// How well a word fits a function: most in its name, least in its description.
fn weight(word: &str, function: &Function) -> f64 {
    let tool = &function.tool;
    let fits = |known: String| {
        if known == word {
            1.0
        } else if is_akin(&known, word) {
            0.6
        } else {
            0.0
        }
    };
    let best = |text: &str| words(text).map(fits).fold(0.0, f64::max);
    let title = tool.title.as_deref().unwrap_or_default();
    let places = [
        (6.0, best(&function.name)),
        (4.0, best(title)),
        (2.0, best(&tool.text)),
    ];
    places.iter().map(|(weight, fit)| weight * fit).sum()
}

/// Searches the functions of a key, the best ones first.
pub fn search<'a>(view: &'a View, what: &str, group: Option<&str>) -> Vec<&'a Function> {
    let is_in = |function: &&Function| group.is_none_or(|group| function.group() == group);
    let functions: Vec<_> = view.functions().filter(is_in).collect();
    let mut points: BTreeMap<usize, f64> = BTreeMap::new();
    for typed in words(what).filter(|word| !EMPTY.contains(&word.as_str())) {
        let same = SAME.iter().filter(|same| same.contains(&typed.as_str()));
        let others = same
            .flat_map(|same| same.iter())
            .filter(|word| **word != typed);
        let others: Vec<_> = others.map(|word| (0.4, (*word).to_owned())).collect();
        let every = std::iter::once((1.0, typed.clone())).chain(others);
        let every: Vec<_> = every.collect();
        let fits = functions.iter().map(|function| {
            let fits = every
                .iter()
                .map(|(counts, word)| counts * weight(word, function));
            fits.fold(0.0, f64::max)
        });
        let fits: Vec<f64> = fits.collect();
        // A word that fits everywhere says little.
        let count = |all: usize| f64::from(u32::try_from(all).unwrap_or(u32::MAX));
        let found = count(fits.iter().filter(|fit| **fit > 0.0).count());
        let rare = (1.0 + count(functions.len()) / (1.0 + found)).ln();
        for (at, fit) in fits.into_iter().enumerate().filter(|(_, fit)| *fit > 0.0) {
            *points.entry(at).or_default() += fit * rare;
        }
    }
    let mut found: Vec<_> = points.into_iter().collect();
    found.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    let found = found.into_iter().take(MOST_FOUND);
    found
        .filter_map(|(at, _)| functions.get(at).copied())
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
