use std::sync::Arc;

use soulkit::testing::{
    English, Somebody, check_commands, check_languages, check_random_lines, folder, type_line,
};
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

#[test]
fn languages_fit() {
    check_languages(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lang"));
}

/// A plugin with two functions and no key.
fn state(name: &str) -> Arc<State> {
    let (state, problems) = State::open(&folder(name));
    assert!(problems.is_empty(), "{problems:?}");
    state.core.offer(vec![Source::new(
        None,
        [
            Tool::read("players.list", "Who is online.").title("Players"),
            Tool::danger("players.kick", "Throws a player out."),
        ],
    )]);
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
        ("/soulmcp key rights helper", "questions is lifted"),
        ("/soulmcp key lock helper questions", "In force again"),
        ("/soulmcp key rights helper", "All locks are in force"),
        ("/soulmcp key unlock helper secret", "no lock secret"),
        (
            "/soulmcp key unlock helper secrets",
            "provider of its model",
        ),
        ("/soulmcp key unlock helper all", "limits is lifted"),
        ("/soulmcp key rights helper", "private is lifted"),
        ("/soulmcp log helper", "key.unlock · changed"),
        (
            "/soulmcp key lock helper all",
            "questions, secrets, private, limits",
        ),
        (
            "/soulmcp key ask-program helper on",
            "can be set to say yes",
        ),
        ("/soulmcp key rights helper", "also asked in its program"),
        ("/soulmcp log helper", "key.ask-program · changed"),
        ("/soulmcp key ask-program helper off", "only in the game"),
        ("/soulmcp key create free full claude unlocked", ""),
        ("/soulmcp key rights free", "limits is lifted"),
        ("/soulmcp log free", "key.create · changed"),
        ("/soulmcp key remove free", "removed"),
        ("/soulmcp key pause helper", "rests"),
        ("/soulmcp", "1 keys, 0 of them not paused. 2 functions."),
        ("/soulmcp key list", "helper · look · paused"),
        ("/soulmcp key resume helper", "goes on"),
        ("/soulmcp key level helper full", "level full"),
        ("/soulmcp key limit helper calls-a-minute 5", "changed"),
        (
            "/soulmcp key limit helper blocks-an-hour 90000000",
            "changed",
        ),
        ("/soulmcp key area helper world", "two opposite corners"),
        (
            "/soulmcp key area helper world 9,70,9 0,60,0",
            "only within 0 60 0 to 9 70 9 in world",
        ),
        ("/soulmcp key rights helper", "only within 0 60 0"),
        ("/soulmcp key area helper off", "all of its worlds again"),
        ("/soulmcp trust helper", "Only a player in the game"),
        (
            "/soulmcp trust helper abcdefgh",
            "Only a player in the game",
        ),
        ("/soulmcp trust helper no", "on behalf of nobody"),
        ("/soulmcp trust", "No agent builds on behalf"),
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
        said.contains("Copy the key") && !said.contains("Bearer"),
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
    let said = says(&player, "/soulmcp key unlock mine all");
    assert!(said.contains("Only the console"), "{said}");
    let said = says(&player, "/soulmcp key create other look claude unlocked");
    assert!(said.contains("Only the console"), "{said}");
    let said = says(&player, "/soulmcp key rights other");
    assert!(said.contains("no key other"), "{said}");
    let said = says(&player, "/soulmcp key ask-program mine on");
    assert!(said.contains("Only the console"), "{said}");
    let said = says(&player, "/soulmcp key confirm mine never");
    assert!(said.contains("Only the console"), "{said}");
}

#[test]
fn what_nobody_has_typed_at_the_console_lifts_nothing() {
    let state = state("untyped");
    let mut console = Somebody::console(Arc::clone(&state));
    says(&console, "/soulmcp key create helper look");
    for attended in [Some(false), None] {
        console.attended = attended;
        let said = says(&console, "/soulmcp key unlock helper all");
        assert!(said.contains("not by RCON"), "{said}");
        let said = says(&console, "/soulmcp key level helper full");
        assert!(said.contains("not by RCON"), "{said}");
    }
    console.attended = Some(true);
    let said = says(&console, "/soulmcp key unlock helper secrets");
    assert!(said.contains("secrets is lifted for helper"), "{said}");
}

#[test]
fn only_a_player_who_has_read_the_question_lets_an_agent_build_for_them() {
    let state = state("trust");
    let console = Somebody::console(Arc::clone(&state));
    says(&console, "/soulmcp key create helper look");
    let id = state.core.keys().find("helper").unwrap().to_owned();
    let player = Somebody::player(Arc::clone(&state));
    let asked = says(&player, "/soulmcp trust helper");
    assert!(
        asked.contains("no commands") && asked.contains("To agree, type /soulmcp trust helper ")
    );
    // A sign they click knows no code, and a wrong one ends the question.
    for wrong in ["yes", "abcdefgh"] {
        let said = says(&player, &format!("/soulmcp trust helper {wrong}"));
        assert!(said.contains("does not count"), "{said}");
    }
    assert_eq!(state.gate.trusts.all().len(), 0);
    let who = match Caller::sender(&player) {
        Sender::Player(id) => id,
        _ => 0,
    };
    let code = "code".to_owned();
    state
        .gate
        .trusts
        .offer(&id, who, code, std::time::Instant::now());
    let said = says(&player, "/soulmcp trust helper code");
    assert!(said.contains("on your behalf now"), "{said}");
    assert!(state.gate.trusts.holds(&id, who));
    assert!(says(&console, "/soulmcp key rights helper").contains("Builds on behalf of"));
    // Everybody sees their own, and the console ends it for all.
    let other = Somebody::player(Arc::clone(&state)).without("soulmcp.key.list");
    assert!(says(&other, "/soulmcp trust").contains("end it"));
    assert!(says(&console, "/soulmcp trust").contains("end it"));
    assert!(says(&console, "/soulmcp trust helper no").contains("not build on behalf"));
    assert_eq!(state.gate.trusts.all().len(), 0);
    let log = says(&console, "/soulmcp log helper");
    assert_eq!(log.matches("trust · changed").count(), 2, "{log}");
}

#[test]
fn a_plugin_is_allowed_and_shut_out() {
    let state = state("plugins");
    let price = Tool::read("price", "What it costs.");
    state.core.offer(vec![Source::new(Some("shop"), [price])]);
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

/// Lets the agent of a key ask for something dangerous.
fn asks(state: &State, input: &str) {
    use soulkit_api::sdk::calls::Data;
    use soulmcp_core::jobs::Asked;
    use soulmcp_core::journal::Shown;
    use soulmcp_core::told::Question;

    let id = state.core.keys().find("helper").unwrap().to_owned();
    let asked = Asked {
        id,
        key: "helper".to_owned(),
        function: "players.kick".to_owned(),
        player: None,
        input: Data::Fields([("why".to_owned(), Data::from(input))].into()),
        shown: Shown::of(&serde_json::json!({ "why": input })),
        question: Question::from("Kick")
            .with_words(&input[..3])
            .with_words_of_plugin("Kick it."),
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    state.gate.jobs.ask(asked, until, 9, || Ok(())).unwrap();
}

#[test]
fn people_answer_the_questions_of_agents() {
    let state = state("questions");
    let console = Somebody::console(Arc::clone(&state));
    says(&console, "/soulmcp key create helper full");
    asks(&state, "one");
    asks(&state, "two");
    let names: Vec<_> = (0..700).map(|number| format!("name-{number}")).collect();
    asks(&state, &names.join(" "));
    let said = says(&console, "/soulmcp details 1");
    assert!(
        said.contains("helper waits for you: Kick (players.kick)"),
        "{said}"
    );
    assert!(
        said.contains("\nThe plugin writes: \"Kick it.\"\nThe agent writes: \"one\"")
            && said.contains("why: \"one\"")
            && said.contains("yes, 1 · no · details"),
        "{said}"
    );
    let details = |page| says(&console, &format!("/soulmcp details 3 -p {page}"));
    assert!(details(1).contains("name-9 ") && !details(1).contains("name-699"));
    assert!((1..9).any(|page| details(page).contains("name-699")));
    assert!(says(&console, "/soulmcp no 1 not today").contains("is told no"));
    assert!(says(&console, "/soulmcp yes 1").contains("No question with the number 1"));
    let kick = format!("{FUNCTION}players.kick");
    let player = Somebody::player(Arc::clone(&state)).without(&kick);
    let said = says(&player, "/soulmcp yes 2");
    assert!(said.contains("yourself to agree"), "{said}");
    for function in ["command.run", "undo.run"] {
        assert!(soulmcp_core::doors::asks_each_time(function), "{function}");
    }
    assert!(says(&console, "/soulmcp yes 2 always").contains("60 minutes"));
    assert!(says(&console, "/soulmcp yes 3").contains("may go on"));
    assert_eq!(state.gate.jobs.questions().len(), 0);
    state.close();
}

/// What a key without private data reads of the lines the console has shown, written as the server
/// writes them.
fn read_by_others(shown: &[String], text: Option<&str>, sees_private: bool) -> Vec<String> {
    use soulmcp_core::hide::Hide;
    use soulmcp_core::server_log::{Level, Wanted, read};

    let lines = shown.iter().flat_map(|answer| {
        let lines = answer.lines().enumerate();
        lines.map(|(at, line)| {
            let indent = if at == 0 { "" } else { "  " };
            format!("[11:00:00] [Server thread/INFO]: [soulmcp] {indent}{line}\n")
        })
    });
    let log: String = lines.collect();
    let wanted = Wanted {
        level: Level::Trace,
        since: None,
        until: None,
        plugin: None,
        text,
        limit: 200,
        bytes: 100_000,
        before: None,
        sees_chat: true,
        sees_comings: sees_private,
    };
    let (length, mut hide) = (log.len() as u64, Hide::new(sees_private));
    let file = std::io::Cursor::new(log);
    let found = read(file, length, 0, &wanted, &mut hide, &|_| false);
    let entries = found.unwrap().unwrap().entries.into_iter();
    entries.map(|entry| entry.text).collect()
}

#[test]
fn whoever_reads_the_log_finds_no_arguments_in_it() {
    let state = state("log-arguments");
    let console = Somebody::console(Arc::clone(&state));
    says(&console, "/soulmcp key create helper full");
    asks(&state, "739215 coins");
    let shown = [
        "/soulmcp details 1",
        "/soulmcp no 1 not 739215",
        "/soulmcp log helper",
        "/soulmcp key list",
    ];
    let mut shown = shown.map(|line| says(&console, line)).to_vec();
    assert!(shown[0].contains("why: \"739215 coins\""), "{shown:?}");
    // As `log.also-console` shows it.
    let calls = state.gate.journal.last(None, 9).into_iter();
    shown.extend(calls.map(|call| call.to_string()));
    let read = read_by_others(&shown, None, false);
    assert!(!read.iter().any(|line| line.contains("739")), "{read:?}");
    let asked = "The agent helper waits for you: <hidden> (players.kick)";
    assert!(read.iter().any(|line| line == asked), "{read:?}");
    assert_eq!(read_by_others(&shown, Some("739215"), false), [""; 0]);
    assert_ne!(read_by_others(&shown, Some("739215"), true), [""; 0]);
    state.close();
}

#[test]
fn people_see_what_can_be_taken_back() {
    use soulmcp_core::undo::{How, New, Whose};

    let state = state("undo");
    let console = Somebody::console(Arc::clone(&state));
    assert!(says(&console, "/soulmcp undo").contains("nothing that can be"));
    let whose = Whose {
        id: "k1",
        key: "helper",
        function: "worlds.set",
    };
    let how = How {
        kind: "nothing we know".to_owned(),
        data: serde_json::Value::Null,
    };
    let new = New {
        about: "The time is\nchanged.".to_owned(),
        how,
        kept_bytes: None,
    };
    let now = soulmcp_core::gate::now();
    let settings = state.core.settings.get();
    let number = state.gate.undos.begin(whose, new, &[], now, &settings.undo);
    state.gate.undos.has_happened(number.unwrap());
    let said = says(&console, "/soulmcp undo");
    assert!(
        said.contains("1 · 0 min ago · helper · The time ischanged."),
        "{said}"
    );
    assert!(says(&console, "/soulmcp undo 1").contains("taken back"));
    state.close();
    // What cannot be taken back stays in the list.
    assert_eq!(state.gate.undos.list(None).len(), 1);
}

#[test]
fn the_emergency_stop_outlives_a_restart() {
    let state = state("stop");
    let console = Somebody::console(Arc::clone(&state));
    assert!(says(&console, "/soulmcp stop").contains("Stopped"));
    assert!(state.gate.is_over() && crate::connection::is_stopped(&state));
    assert!(says(&console, "/soulmcp").contains("emergency stop is on"));
    assert!(says(&console, "/soulmcp start").contains("no key that counts"));
    assert!(!state.gate.is_over() && !crate::connection::is_stopped(&state));
}
