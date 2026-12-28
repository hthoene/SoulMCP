//! How an agent sees its functions: all of them, or a few and a way to the others.

use std::sync::Arc;

use serde_json::{Value, json};
use soulkit_api::tools::{Bound, Class, FOR, Tool, json as data};

use crate::key::{Confirm, Listing};
use crate::register::Function;
use crate::search::search;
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

/// With fewer functions there is nothing to search for.
const FEW: usize = 31;
/// Those of the short list, which are needed all the time.
const ALWAYS: [&str; 9] = [
    "events.wait",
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

/// Whether this name is one of the ways to other functions, so that no plugin can have it.
pub fn is_door(called: &str) -> bool {
    called == FIND || DOORS.iter().any(|(door, _)| *door == called)
}

/// Whether a program sees only a few of the functions. `client` is what it calls itself, `from` the
/// number of the settings, and `before` what it was told while it is connected: that changes only
/// when there are twice as many as would have been too many, so that plugins that come and go around
/// the number change nothing.
pub fn is_short(view: &View, client: Option<&str>, from: usize, before: Option<bool>) -> bool {
    match view.key.listing {
        Listing::Short => true,
        Listing::All => false,
        Listing::Auto => {
            let client = client.unwrap_or_default().to_ascii_lowercase();
            let loads_later = LOADS_LATER.iter().any(|known| client.starts_with(known));
            let from = if from == 0 { usize::MAX } else { from };
            let from = if loads_later { from } else { from.min(FEW) };
            let count = view.functions().count();
            match before {
                Some(true) => true,
                Some(false) => count >= from.saturating_mul(2),
                None => count >= from,
            }
        }
    }
}

fn is_always(function: &Function) -> bool {
    ALWAYS.contains(&function.name.as_str())
}

/// Whether two lists say the same, without writing them. The functions of plugins that have not
/// changed are the very same ones.
pub fn is_same_list<'a>(one: (&'a View, bool), other: (&'a View, bool)) -> bool {
    let shown = |(view, is_short): (&'a View, bool)| {
        let all = view.functions();
        all.filter(move |function| !is_short || is_always(function))
    };
    let is_same = |(a, b): (&Function, &Function)| {
        a.called == b.called
            && (Arc::ptr_eq(&a.tool, &b.tool) || described(a, one.0) == described(b, other.0))
    };
    one.1 == other.1
        && one.0.key.asks() == other.0.key.asks()
        && shown(one).count() == shown(other).count()
        && shown(one).zip(shown(other)).all(is_same)
}

/// What `tools/list` answers.
pub fn list(view: &View, is_short: bool) -> Vec<Value> {
    let all = view.functions();
    if !is_short {
        return all.map(|function| described(function, view)).collect();
    }
    let few = all.filter(|function| is_always(function));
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

/// Whether nobody can agree to a function for a while: each call does something else, and nothing here
/// knows what comes of it. An undo does what other functions do that ask each time.
pub fn asks_each_time(function: &str) -> bool {
    let all = [
        "command.run",
        "datapacks.switch",
        "datapacks.write",
        "plugins.api-call",
        "undo.run",
    ];
    all.contains(&function)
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
    if asks_always(view.key.asks(), function) {
        text.push_str(" A person has to agree first.");
    } else if function.tool.long {
        text.push_str(" If it takes long, you get a job number for jobs_wait.");
    }
    text
}

/// What a function takes, with the wish for a preview and the player it is for if it knows them.
fn input(function: &Function) -> Value {
    let mut schema = data::from_data(function.tool.input.data().clone());
    if function.tool.preview {
        schema["properties"][PREVIEW] = json!({
            "type": "boolean", "description": "Only say what would happen, and do nothing.",
        });
    }
    if crate::gate::heeds(&function.tool, &Bound::Player) {
        schema["properties"][FOR] = json!({
            "type": "string",
            "description": "The player who asked you for it. It is then done on their behalf: only what \
                they may, and theirs to take back. They have to trust your key.",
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
/// What a call through a door has beside the name and the input, in words. Passed over in silence, the
/// function would only miss it.
pub fn misplaced(given: &Value) -> Option<String> {
    let mut fields = given.as_object()?.keys();
    let field = fields.find(|field| !matches!(field.as_str(), "name" | "input"))?;
    let field = crate::hide::line(field, 80);
    Some(format!(
        "name and input, not {field}. What the function takes stands in input."
    ))
}
