use std::sync::Arc;

use soulkit::testing::{English, Somebody, check_commands, check_random_lines, folder, type_line};
use soulkit_api::tools::Tool;
use soulmcp_core::node::FUNCTION;
use soulmcp_core::register::Source;

use super::*;
use crate::state::State;

const SOURCES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

fn english() -> English {
    English::read(
        "soulmcp",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../lang"),
    )
}

/// A plugin with two functions and no key.
fn state(name: &str) -> Arc<State> {
    let (state, problems) = State::open(&folder(name));
    assert!(problems.is_empty(), "{problems:?}");
    state.core.offer(vec![Source {
        tools: vec![
            Tool::read("players.list", "Who is online.").title("Players"),
            Tool::danger("players.kick", "Throws a player out."),
        ],
        ..Source::default()
    }]);
    Arc::new(state)
}

fn says(who: &Somebody<SoulMcp>, line: &str) -> String {
    type_line(ALL, line, who, &english()).lines.join("\n")
}

#[test]
fn all_commands_and_texts_are_described() {
    let console = Somebody::console(state("described"));
    check_commands(ALL, &console, &english(), SOURCES);
    check_random_lines(ALL, &console, &["players.list", "look", "helper"]);
}

#[test]
fn a_key_of_the_console_goes_through_all_that_can_happen_to_it() {
    let state = state("console");
    let console = Somebody::console(Arc::clone(&state));
    let lines = [
        ("/soulmcp key list", "There are no keys yet"),
        ("/soulmcp key create helper look claude", ""),
        ("/soulmcp key create helper look", "already"),
        ("/soulmcp test helper players.list", "yes, by"),
        ("/soulmcp test helper players.kick", "level look does not"),
        (
            "/soulmcp key allow helper players.kick",
            "may use players.kick",
        ),
        ("/soulmcp test helper players.kick", "yes, by players.kick"),
        ("/soulmcp key deny helper players.*", "no longer"),
        ("/soulmcp test helper players.list", "denies it"),
        ("/soulmcp key reset helper players.*", "decides again"),
        ("/soulmcp key rights helper", "players: kick, list"),
        ("/soulmcp key confirm helper never", "never asks"),
        ("/soulmcp key pause helper", "rests"),
        ("/soulmcp", "1 keys, 0 of them not paused. 2 functions."),
        ("/soulmcp key list", "helper – look, paused"),
        ("/soulmcp key resume helper", "goes on"),
        ("/soulmcp key level helper full", "level full"),
        ("/soulmcp key limit helper calls-a-minute 5", "changed"),
        ("/soulmcp key remove helper", "removed"),
        ("/soulmcp key rights helper", "There is no key helper"),
    ];
    for (line, part) in lines {
        let said = says(&console, line);
        assert!(said.contains(part), "{line}: {said}");
    }
}

#[test]
fn a_whole_key_is_never_shown_and_only_the_owner_can_read_its_file() {
    use std::os::unix::fs::PermissionsExt as _;

    let state = state("shown");
    let console = Somebody::console(Arc::clone(&state));
    let said = says(&console, "/soulmcp key create helper look claude");
    let file = state.core.folder().join("new-key.txt");
    let text = std::fs::read_to_string(&file).unwrap();
    let key = text
        .split("Bearer ")
        .nth(1)
        .unwrap()
        .trim_end_matches(['"', '\n']);
    assert!(text.starts_with("claude mcp add --transport http soulmcp http://127.0.0.1:25590/mcp"));
    assert!(key.len() > 64 && !said.contains(key));
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let kept = std::fs::read_to_string(state.core.folder().join("keys.toml")).unwrap();
    let secret = key.rsplit('_').next().unwrap();
    assert!(!kept.contains(secret));

    let player = Somebody::player(state);
    let said = says(&player, "/soulmcp key create mine look");
    assert!(
        said.contains("[Copy the key]") && !said.contains("Bearer"),
        "{said}"
    );
}

#[test]
fn a_player_gives_only_what_they_have() {
    let state = state("player");
    let kick = format!("{FUNCTION}players.kick");
    let player = Somebody::player(Arc::clone(&state)).without(&kick);
    says(&player, "/soulmcp key create mine look");
    says(&player, "/soulmcp key allow mine players.*");
    let said = says(&player, "/soulmcp test mine players.kick");
    assert!(said.contains("whoever made the key"), "{said}");
    let said = says(&player, "/soulmcp key confirm mine never");
    assert!(said.contains("Only the console"), "{said}");
}

#[test]
fn a_plugin_is_allowed_and_shut_out() {
    let state = state("plugins");
    let price = Tool::read("price", "What it costs.");
    state.core.offer(vec![Source {
        plugin: Some("shop".to_owned()),
        tools: vec![price],
        ..Source::default()
    }]);
    let console = Somebody::console(state);
    for (line, part) in [
        ("/soulmcp functions", "shop.price"),
        ("/soulmcp allow-plugin shop no", "No agent"),
        ("/soulmcp functions", "agents: 0"),
        ("/soulmcp allow-plugin shop", "count now"),
        ("/soulmcp functions shop", "shop.price"),
        ("/soulmcp allow-plugin a:b", "no id"),
    ] {
        let said = says(&console, line);
        assert!(said.contains(part), "{line}: {said}");
    }
}
