//! `docs/reference.md`: written from the descriptions of everything, and compared with them.

use std::sync::Arc;

use soulkit::testing::{English, Reference, code, folder};
use soulmcp_core::commands::COMMAND;
use soulmcp_core::core::{By, Change};
use soulmcp_core::doors;
use soulmcp_core::node::Entry;
use soulmcp_core::settings::Settings;
use soulmcp_core::view::View;

use crate::commands::{ALL, COMMANDS, key};
use crate::state::State;

const ABOUT: &str = "\
Every command, permission and setting of SoulMCP. How they work together is in the
[specification](specification.md).

`<name>` has to be typed, `[name]` can be left out. Switches such as `-p` can stand anywhere.";

const PERMISSIONS: &str = "\
Operators have all of them, nobody else has any. What a key may do is no permission of a player, but
has names of the same kind: `soulmcp.fn.players.list` for a function. A player can give a key only
those they have themself.";

const SETTINGS: &str = "\
They are in `plugins/soulmcp/config.toml`; `/soulmcp reload` reads them again.";

const FUNCTIONS: &str = "\
What agents can call, and the levels a key can begin with. `soulmcp key allow` and `deny` change it
for a single key. Functions of other plugins are not here: `/soulmcp functions` lists them.
`command.run` and `command.help` are there only for a key that may run a command:
`soulmcp key allow <key> soulmcp.command.<name>`.";

const BESIDE: &str = "\
They have no right of their own: a key has each with the functions it needs. Whoever has
`events.wait` hears of the events of its functions. Those of other plugins come on top.";

/// The permissions that belong to no command.
const EXTRA: &[(&str, &str)] = &[
    (
        "soulmcp.files.<name>",
        "Giving a key this folder of `files.roots` in the settings.",
    ),
    (
        "soulmcp.fn.<function>",
        "Giving a key this function, such as `soulmcp.fn.players.list`.",
    ),
    (
        "soulmcp.page.<read|change|secret>.<plugin>.<page>",
        "Giving a key this page of a plugin: to see it, to change it, or to set a password there.",
    ),
    (
        "soulmcp.see.private",
        "Giving a key the right to see addresses of players, private messages, and when exactly somebody was here.",
    ),
    (
        "soulmcp.world.<world>",
        "Giving a key what belongs to this world.",
    ),
];

#[test]
fn the_reference_is_up_to_date() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let english = English::read("soulmcp", format!("{root}/lang"));
    let mut page = Reference::new("Reference", ABOUT, &english);
    page.section("SoulMCP itself", "");
    page.commands(COMMANDS.iter().copied());
    page.section("Keys", "");
    page.commands(key::COMMANDS.iter().copied());
    page.section("Functions for agents", FUNCTIONS);
    let views = views("reference");
    let titles = ["Function", "Class", "What it does"];
    let level = |place: usize| {
        place
            .checked_sub(titles.len())
            .and_then(|place| views.get(place))
    };
    let columns: [&str; 9] = std::array::from_fn(|place| {
        level(place).map_or_else(|| titles[place], |view| view.key.level.as_str())
    });
    let rows = views.last().unwrap().functions().map(|function| {
        let tool = &function.tool;
        let about = [
            code(&function.name),
            tool.class.word().to_owned(),
            tool.text.clone(),
        ];
        std::array::from_fn(|place| match level(place) {
            Some(view) if view.function(&function.name).is_some() => "yes".to_owned(),
            Some(_) => String::new(),
            None => about[place].clone(),
        })
    });
    page.table(columns, rows);
    page.section("Resources, prompts and events", BESIDE);
    let full = views.last().unwrap();
    let resources = full.resources().map(|one| {
        let about = &one.what;
        [code(&one.uri()), about.text.clone(), code(&about.function)]
    });
    page.table(["Resource", "What it holds", "Needs"], resources);
    let prompts = full.prompts().map(|one| {
        let blanks = one.what.blanks.iter().map(|blank| code(&blank.name));
        let needs = one.needs.iter().map(|name| code(name));
        [
            code(&one.called()),
            one.what.text.clone(),
            blanks.collect::<Vec<_>>().join(", "),
            needs.collect::<Vec<_>>().join(", "),
        ]
    });
    page.table(["Prompt", "What it does", "Fields", "Needs"], prompts);
    let kinds = full.kinds().map(|one| {
        let about = &one.what;
        [code(&one.name), about.text.clone(), code(&about.function)]
    });
    page.table(["Event", "When", "Needs"], kinds);
    page.section("Permissions", PERMISSIONS);
    page.permissions(ALL, EXTRA, "soulmcp", format!("{root}/crates/soulmcp"));
    page.section("Settings", SETTINGS);
    page.settings::<Settings>();
    page.check(format!("{root}/docs/reference.md"));
}

/// What a key of each level sees, `full` at the end.
fn views(name: &str) -> Vec<Arc<View>> {
    let (state, _) = State::open(&folder(name));
    let levels = ["none", "look", "moderate", "build", "operate", "full"];
    assert_eq!(state.core.levels().len(), levels.len());
    let views = levels.iter().map(|level| {
        let id = state
            .core
            .create(level, level, [0; 32], 0, By::Console)
            .unwrap();
        // The functions for commands are there only for a key that may run one.
        let command = Change::Right(Entry::allowing(format!("{COMMAND}list")));
        state.core.change(&id, command, By::Console).unwrap();
        state.core.view(&id).unwrap()
    });
    views.collect()
}

/// Agents pay for each word before they have done anything.
#[test]
fn the_functions_are_described_in_few_words() {
    let views = views("words");
    let full = views.last().unwrap();
    // A token has about four letters; JSON has a little less.
    let tokens = |list: &[serde_json::Value]| {
        let all: usize = list.iter().map(|one| one.to_string().len()).sum();
        all * 2 / 7
    };
    let short = tokens(&doors::list(full, true));
    assert!(short < 6000, "the short list has {short} tokens");
    for function in full.functions() {
        let tool = &function.tool;
        assert!(tool.text.len() <= 600, "{}", function.name);
        assert!(tool.input.names().count() <= 12, "{}", function.name);
    }
    eprintln!(
        "the short list has {short} tokens, all {}",
        tokens(&doors::list(full, false))
    );
}
