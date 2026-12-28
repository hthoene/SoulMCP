//! Whether an agent finds what it needs: the sentences of `scripts/bench/sentences.txt`, asked of all
//! functions, ours and those of `examples/shop` and the planned ones the bench has, alone and among
//! 2,000 of plugins that are not there (`scripts/bench/many.txt`).

use std::collections::BTreeMap;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{Map, json};
use soulkit::testing::folder;
use soulkit_api::tools::{Class, Schema, Tool, json};
use soulkit_api::{Unknown, Value as _};
use soulmcp_core::commands::COMMAND;
use soulmcp_core::core::{By, Change};
use soulmcp_core::doors;
use soulmcp_core::node::Entry;
use soulmcp_core::register::{OUR_GROUPS, Source};
use soulmcp_core::search::search;
use soulmcp_core::view::View;

use crate::state::State;

const PLANNED: &str = include_str!("../../../../scripts/bench/functions.txt");
const MANY: &str = include_str!("../../../../scripts/bench/many.txt");
const SENTENCES: &str = include_str!("../../../../scripts/bench/sentences.txt");

fn lines(text: &str) -> impl Iterator<Item = Vec<&str>> {
    let lines = text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    lines.map(|line| line.split('|').map(str::trim).collect())
}

/// A planned function, under the full name it will have.
fn planned(line: &[&str]) -> Tool {
    let mut tool = Tool::read(line[0], line[2]);
    let field = |field: &str| {
        let (head, about) = field.split_once('=').unwrap();
        let (name, form) = head.split_once(':').unwrap();
        let name = name.trim_end_matches('!');
        // One letter is a type, several are the words it can be.
        let words: Vec<_> = form.split('/').filter(|word| word.len() > 1).collect();
        (name.to_owned(), {
            let mut field = json!({ "type": "string", "description": about });
            if !words.is_empty() {
                field["enum"] = words.into();
            }
            field
        })
    };
    let fields = line[3]
        .split(".;")
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let fields: Map<_, _> = fields.map(field).collect();
    let schema = json!({ "type": "object", "properties": fields });
    tool.input = Schema::read(&json::to_data(schema).unwrap(), Unknown::Refused).unwrap();
    tool.class = match line[1] {
        "read" => Class::Read,
        "change" => Class::Change,
        _ => Class::Danger,
    };
    tool
}

/// What the invented plugins offer.
fn many() -> Vec<Source> {
    let (verbs, plugins): (Vec<_>, Vec<_>) = lines(MANY).partition(|line| line[0].starts_with('*'));
    let source = |line: &Vec<&str>| {
        let things = line[2].split(", ");
        let functions = things.flat_map(|thing| {
            verbs.iter().map(move |verb| {
                let name = format!("{}-{thing}", verb[0].trim_start_matches('*'));
                let filled = |text: &str| {
                    let text = text.replace("%a", line[1]).replace("%t", thing);
                    text.replace("%s", &format!("{thing}s"))
                };
                planned(&[&name, verb[1], &filled(verb[2]), &filled(verb[3])])
            })
        });
        Source::new(Some(line[0]), functions)
    };
    plugins.iter().map(source).collect()
}

/// All functions there are and those that are planned, with these of other plugins.
fn ours_and(others: Vec<Source>) -> (State, String) {
    let (state, _) = State::open(&folder(&format!("finding-{}", others.len())));
    let mut ours = super::source(&[]);
    let is_new = |tool: &Tool| ours.tools.iter().all(|known| known.name != tool.name);
    let planned: Vec<_> = lines(PLANNED)
        .map(|line| planned(&line))
        .filter(is_new)
        .collect();
    let (own, foreign): (Vec<_>, Vec<_>) = planned.into_iter().partition(|tool| {
        let group = tool.name.split('.').next().unwrap();
        OUR_GROUPS.contains(&group)
    });
    ours.tools.extend(own.into_iter().map(Arc::new));
    // Those of our other plugins come from there.
    let mut plugins: BTreeMap<String, Vec<Tool>> = BTreeMap::new();
    for mut tool in foreign {
        let (plugin, name) = tool.name.split_once('.').unwrap();
        let (plugin, name) = (plugin.to_owned(), name.to_owned());
        tool.name = name;
        plugins.entry(plugin).or_default().push(tool);
    }
    let price = Tool::read("price", "What an item costs in the shop.");
    let set = Tool::change("set-price", "Changes what an item costs in the shop.");
    plugins.insert("shop".to_owned(), vec![price, set]);
    let plugins = plugins.into_iter();
    let plugins = plugins.map(|(plugin, tools)| Source::new(Some(&plugin), tools));
    let all = std::iter::once(ours).chain(plugins).chain(others).collect();
    assert_eq!(state.core.offer(all), []);
    let id = state
        .core
        .create("all", "full", [0; 32], 0, By::Console)
        .unwrap();
    // Without one it has none of the functions for commands.
    let command = Change::Right(Entry::allowing(format!("{COMMAND}list")));
    state.core.change(&id, command, By::Console).unwrap();
    (state, id)
}

/// The sentences whose function is not among the first three.
fn not_found(view: &View) -> Vec<String> {
    let mut wrong = Vec::new();
    for line in lines(SENTENCES) {
        let right: Vec<_> = line[1].split(", ").collect();
        for name in &right {
            assert!(view.function(name).is_some(), "there is no {name}");
        }
        let found = search(view, line[0], None);
        let first: Vec<_> = found.iter().take(3).map(|one| one.name.as_str()).collect();
        if !first.iter().any(|name| right.contains(name)) {
            wrong.push(format!("{} -> {first:?}, not {right:?}", line[0]));
        }
    }
    wrong
}

#[test]
fn the_right_function_is_among_the_first_three() {
    for (others, least) in [(Vec::new(), 110), (many(), 2100)] {
        let (state, id) = ours_and(others);
        let view = state.core.view(&id).unwrap();
        let count = view.functions().count();
        assert!(count > least, "only {count} functions");
        let wrong = not_found(&view);
        let text = wrong.join("\n");
        assert!(
            wrong.is_empty(),
            "{} not found among {count}:\n{text}",
            wrong.len()
        );
    }
}

/// What thousands of functions cost, with the time in the middle of many tries. On a quiet machine:
/// `cargo test --profile trial -p soulmcp --lib costs -- --ignored --nocapture`.
#[test]
#[ignore = "measures"]
fn costs() {
    let time = |what: &str, run: &mut dyn FnMut()| {
        let mut times: Vec<_> = (0..41)
            .map(|_| {
                let start = Instant::now();
                run();
                start.elapsed()
            })
            .collect();
        times.sort();
        eprintln!("  {what}: {:?} ({:?} at best)", times[20], times[0]);
    };
    let memory = || {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let line = status.lines().find(|line| line.starts_with("RssAnon"));
        line.unwrap_or_default().to_owned()
    };
    let quarter: Vec<_> = many().into_iter().take(4).collect();
    for others in [Vec::new(), quarter, many()] {
        let mut sources = others.clone();
        let (state, id) = ours_and(others);
        let view = state.core.view(&id).unwrap();
        eprintln!("{} functions; {}", view.functions().count(), memory());
        black_box(search(&view, "ban player", None));
        eprintln!("  after the first search {}", memory());
        for what in ["ban player", lines(SENTENCES).next().unwrap()[0]] {
            time(&format!("search {what:?}"), &mut || {
                black_box(doors::find(&view, what, None));
            });
        }
        for is_short in [true, false] {
            let list = || json!(doors::list(&view, is_short)).to_string();
            let bytes = list().len();
            time(
                &format!("list, short: {is_short}, {bytes} bytes"),
                &mut || {
                    black_box(list());
                },
            );
        }
        let names = view.functions();
        let names: usize = names
            .map(|one| format!("mcp__soulmcp__{} ", one.called).len())
            .sum();
        eprintln!("  the names alone: {names} bytes");
        let mut is_off = false;
        time("a change of rights", &mut || {
            is_off = !is_off;
            let entry = if is_off { "-server.set" } else { "server.set" };
            let change = Change::Right(Entry::parse(entry).unwrap());
            state.core.change(&id, change, By::Console).unwrap();
            black_box(state.core.view(&id));
        });
        sources.insert(0, super::source(&[]));
        time("a plugin comes or goes", &mut || {
            black_box(state.core.offer(sources.clone()));
        });
        let id = &id;
        time("and the first search after it", &mut || {
            state.core.offer(sources.clone());
            black_box(search(&state.core.view(id).unwrap(), "ban player", None));
        });
    }
}
