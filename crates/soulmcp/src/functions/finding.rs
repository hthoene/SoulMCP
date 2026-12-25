//! Whether an agent finds what it needs: the sentences of `scripts/bench/sentences.txt`, asked of all
//! functions, ours and those of `examples/shop` and the planned ones the bench has.

use serde_json::{Map, json};
use soulkit::testing::folder;
use soulkit_api::tools::{Class, Schema, Tool, json};
use soulkit_api::{Unknown, Value as _};
use soulmcp_core::core::By;
use soulmcp_core::doors;
use soulmcp_core::register::Source;

use crate::state::State;

const PLANNED: &str = include_str!("../../../../scripts/bench/functions.txt");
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

#[test]
fn the_right_function_is_among_the_first_three() {
    let (state, _) = State::open(&folder("finding"));
    let mut ours = super::source(&[]);
    let is_new = |tool: &Tool| ours.tools.iter().all(|known| known.name != tool.name);
    let planned: Vec<_> = lines(PLANNED)
        .map(|line| planned(&line))
        .filter(is_new)
        .collect();
    ours.tools.extend(planned);
    let shop = Source {
        plugin: Some("shop".to_owned()),
        tools: vec![
            Tool::read("price", "What an item costs in the shop."),
            Tool::change("set-price", "Changes what an item costs in the shop."),
        ],
        guide: None,
    };
    assert_eq!(state.core.offer(vec![ours, shop]), []);
    let id = state
        .core
        .create("all", "full", [0; 32], 0, By::Console)
        .unwrap();
    let view = state.core.view(&id).unwrap();
    assert!(view.functions().count() > 110);

    let mut wrong = Vec::new();
    for line in lines(SENTENCES) {
        let right: Vec<_> = line[1].split(", ").collect();
        for name in &right {
            assert!(view.function(name).is_some(), "there is no {name}");
        }
        let found = doors::search(&view, line[0], None);
        let first: Vec<_> = found.iter().take(3).map(|one| one.name.as_str()).collect();
        if !first.iter().any(|name| right.contains(name)) {
            wrong.push(format!("{} -> {first:?}, not {right:?}", line[0]));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} not found:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
